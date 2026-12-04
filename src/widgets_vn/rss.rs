use quick_xml::{Reader, escape::unescape, events::Event};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    time::SystemTime,
};

pub const MAX_FEED_BYTES: usize = 512 * 1024;
pub const MAX_IMAGE_BYTES: usize = 3 * 1024 * 1024;
pub const MAX_ITEMS: usize = 50;
pub const MAX_THUMBNAILS: usize = 128;
pub const THUMBNAIL_SIZE: (u32, u32) = (320, 180);
pub const FEED_TIMEOUT_SECS: u64 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeedGroup {
    News,
    Football,
}

impl Default for FeedGroup {
    fn default() -> Self {
        Self::News
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feed {
    pub id: String,
    pub title: String,
    pub url: String,
    pub enabled: bool,
    #[serde(default)]
    pub group: FeedGroup,
}

impl Feed {
    pub fn defaults() -> Vec<Self> {
        vec![
            Self {
                id: "google-news-vn".into(),
                title: "Google News Việt Nam".into(),
                url: "https://news.google.com/rss?hl=vi&gl=VN&ceid=VN:vi".into(),
                enabled: true,
                group: FeedGroup::News,
            },
            Self {
                id: "vnexpress-latest".into(),
                title: "VnExpress · Tin mới".into(),
                url: "https://vnexpress.net/rss/tin-moi-nhat.rss".into(),
                enabled: true,
                group: FeedGroup::News,
            },
            Self {
                id: "vnexpress-sports".into(),
                title: "VnExpress · Thể thao".into(),
                url: "https://vnexpress.net/rss/the-thao.rss".into(),
                enabled: false,
                group: FeedGroup::Football,
            },
        ]
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub title: String,
    pub link: String,
    pub description: String,
    pub published: String,
    pub thumbnail: Option<String>,
    #[serde(default)]
    pub cached_thumbnail: Option<String>,
}

pub fn parse_feed(xml: &str) -> Result<Vec<Item>, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut items = Vec::new();
    let mut current: Option<Item> = None;
    let mut field = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) => {
                let name = local_name(element.local_name().as_ref());
                if matches!(name.as_str(), "item" | "entry") {
                    current = Some(Item::default());
                    field.clear();
                    continue;
                }
                if let Some(item) = &mut current {
                    if name == "link" {
                        if let Some(href) = attribute(&element, b"href") {
                            item.link = href;
                        } else {
                            field = name;
                        }
                    } else if matches!(name.as_str(), "thumbnail" | "content") {
                        if let Some(url) = attribute(&element, b"url") {
                            item.thumbnail = Some(url);
                        }
                    } else {
                        field = name;
                    }
                }
            }
            Ok(Event::Empty(element)) => {
                if let Some(item) = &mut current {
                    let name = local_name(element.local_name().as_ref());
                    if matches!(name.as_str(), "thumbnail" | "content" | "enclosure")
                        && let Some(url) = attribute(&element, b"url")
                    {
                        let is_image = name != "enclosure"
                            || attribute(&element, b"type")
                                .is_some_and(|kind| kind.starts_with("image/"));
                        if is_image {
                            item.thumbnail = Some(url);
                        }
                    }
                    if name == "link"
                        && let Some(href) = attribute(&element, b"href")
                    {
                        item.link = href;
                    }
                }
            }
            Ok(Event::Text(text)) => {
                if let Some(item) = &mut current {
                    let decoded = std::str::from_utf8(text.as_ref())
                        .map_err(|_| "RSS feed contains invalid text")?;
                    let decoded = unescape(&decoded)
                        .map_err(|_| "RSS feed contains invalid HTML entities")?;
                    append_field(item, &field, &decoded);
                }
            }
            Ok(Event::CData(text)) => {
                if let Some(item) = &mut current {
                    let decoded = std::str::from_utf8(text.as_ref())
                        .map_err(|_| "RSS feed contains invalid CDATA")?;
                    append_field(item, &field, &decoded);
                }
            }
            Ok(Event::End(element)) => {
                let name = local_name(element.local_name().as_ref());
                if matches!(name.as_str(), "item" | "entry") {
                    if let Some(mut item) = current.take() {
                        item.title = clean_text(&item.title);
                        item.description = clean_text(&item.description);
                        if !item.title.is_empty() && !item.link.is_empty() {
                            items.push(item);
                        }
                    }
                    if items.len() >= MAX_ITEMS {
                        break;
                    }
                } else if name == field {
                    field.clear();
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => return Err("RSS feed is not valid XML".into()),
            _ => {}
        }
    }
    if items.is_empty() {
        Err("RSS feed contains no readable items".into())
    } else {
        Ok(items)
    }
}

fn append_field(item: &mut Item, field: &str, value: &str) {
    if matches!(field, "description" | "summary" | "encoded") && item.thumbnail.is_none() {
        item.thumbnail = html_image_url(value);
    }
    let target = match field {
        "title" => &mut item.title,
        "description" | "summary" | "encoded" => &mut item.description,
        "pubDate" | "published" | "updated" => &mut item.published,
        "link" => &mut item.link,
        _ => return,
    };
    if !target.is_empty() {
        target.push(' ');
    }
    target.push_str(value);
}

fn html_image_url(value: &str) -> Option<String> {
    for marker in ["src=\"", "src='"] {
        if let Some((_, tail)) = value.split_once(marker) {
            let quote = marker.chars().last()?;
            let url = tail.split(quote).next()?.trim();
            if url.starts_with("https://") {
                return Some(url.to_owned());
            }
        }
    }
    None
}

/// Bing market code for the thumbnail fallback, keyed by the active app
/// language. Bing's `mkt` param wants a region-localised code; `setlang`
/// wants the bare two-letter code.
fn bing_market(language: crate::i18n::Language) -> &'static str {
    use crate::i18n::Language;
    match language {
        Language::Vi => "vi-VN",
        Language::En => "en-US",
        Language::Zh => "zh-CN",
        Language::De => "de-DE",
        Language::Es => "es-ES",
        Language::Pt => "pt-BR",
        Language::Ja => "ja-JP",
        Language::Ko => "ko-KR",
        Language::Fr => "fr-FR",
        Language::Th => "th-TH",
    }
}

/// Percent-encode one string the way JavaScript's `encodeURIComponent`
/// does: the RFC 3986 unreserved characters (plus a few common symbols)
/// stay intact, and every other byte of the UTF-8 encoding becomes `%HH`.
fn encode_uri_component(value: &str) -> String {
    fn hex(n: u8) -> char {
        match n {
            0..=9 => ('0' as u8 + n) as char,
            _ => ('A' as u8 + n - 10) as char,
        }
    }
    let mut out = String::with_capacity(value.len() * 3);
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => out.push(byte as char),
            b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                out.push(byte as char);
            }
            _ => {
                out.push('%');
                out.push(hex((byte / 16) as u8));
                out.push(hex((byte % 16) as u8));
            }
        }
    }
    out
}

/// Bing thumbnail URL used when a news item has no image of its own. `keyword`
/// is the item's topic/tag when one is known, otherwise empty; `title` is the
/// headline. The `q` value is `${keyword}+${encodeURIComponent(text)}` exactly as
/// specified; when the keyword is empty the leading `+` is dropped so the query
/// is just the encoded headline.
pub fn bing_thumb_url(language: crate::i18n::Language, keyword: &str, title: &str) -> String {
    let lang = language.code();
    let market = bing_market(language);
    let encoded = encode_uri_component(title);
    // Spec: `${keyword}+${encodeURIComponent(text)}`. The keyword slot is left
    // empty when the item carries no topic/tag, so the leading `+` is dropped
    // in that case rather than emitting a stray space-prefixed query.
    let q = if keyword.is_empty() {
        encoded
    } else {
        format!("{keyword}+{encoded}")
    };
    format!(
        "https://th.bing.com/th?mkt={market}&form=HDRSC3&freshness=Week&setlang={lang}&q={q}"
    )
}

fn clean_text(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(1200)
        .collect()
}

fn local_name(value: &[u8]) -> String {
    String::from_utf8_lossy(value)
        .rsplit(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn attribute(element: &quick_xml::events::BytesStart<'_>, name: &[u8]) -> Option<String> {
    element.attributes().flatten().find_map(|attribute| {
        (attribute.key.local_name().as_ref() == name)
            .then(|| {
                attribute
                    .unescape_value()
                    .ok()
                    .map(|value| value.into_owned())
            })
            .flatten()
    })
}

#[derive(Default)]
pub struct ThumbnailCache {
    root: PathBuf,
    entries: HashMap<String, PathBuf>,
}

impl ThumbnailCache {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let _ = fs::create_dir_all(&root);
        Self {
            root,
            entries: HashMap::new(),
        }
    }

    pub fn get(&mut self, url: &str) -> Option<&Path> {
        let path = self
            .entries
            .entry(url.to_owned())
            .or_insert_with(|| self.root.join(format!("{}.jpg", key(url))));
        if path.is_file() {
            let _ = touch(path);
            Some(path.as_path())
        } else {
            None
        }
    }

    pub fn put(&mut self, url: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err("Thumbnail exceeds the download limit".into());
        }
        let image_reader = image::ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|_| "Thumbnail format is unsupported")?;
        let (width, height) = image_reader
            .into_dimensions()
            .map_err(|_| "Thumbnail dimensions could not be read")?;
        if width == 0
            || height == 0
            || width > 4096
            || height > 4096
            || u64::from(width) * u64::from(height) > 16_000_000
        {
            return Err("Thumbnail dimensions exceed the supported limit".into());
        }
        let image = image::load_from_memory(bytes)
            .map_err(|_| "Thumbnail image could not be decoded")?
            .thumbnail_exact(THUMBNAIL_SIZE.0, THUMBNAIL_SIZE.1);
        let mut encoded = Cursor::new(Vec::new());
        image
            .write_to(&mut encoded, image::ImageFormat::Jpeg)
            .map_err(|_| "Thumbnail could not be encoded")?;

        fs::create_dir_all(&self.root).map_err(|error| error.to_string())?;
        let path = self.root.join(format!("{}.jpg", key(url)));
        let temporary = path.with_extension("jpg.tmp");
        fs::write(&temporary, encoded.into_inner()).map_err(|error| error.to_string())?;
        fs::rename(&temporary, &path).map_err(|error| error.to_string())?;
        self.entries.insert(url.to_owned(), path.clone());
        self.trim()?;
        Ok(path)
    }

    fn trim(&self) -> Result<(), String> {
        let mut files = fs::read_dir(&self.root)
            .map_err(|error| error.to_string())?
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let path = entry.path();
                (path.extension().and_then(|extension| extension.to_str()) == Some("jpg"))
                    .then(|| {
                        entry
                            .metadata()
                            .ok()
                            .and_then(|metadata| metadata.modified().ok())
                            .map(|modified| (path, modified))
                    })
                    .flatten()
            })
            .collect::<Vec<_>>();
        files.sort_by_key(|(_, modified)| *modified);
        let excess = files.len().saturating_sub(MAX_THUMBNAILS);
        for (path, _) in files.into_iter().take(excess) {
            fs::remove_file(path).map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}

fn key(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    hex::encode(digest)
}

fn touch(path: &Path) -> std::io::Result<()> {
    fs::File::open(path)?.set_modified(SystemTime::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rss_entities_and_cdata() {
        let xml = r#"<rss><channel><item>
            <title>News &amp; updates</title>
            <link>https://example.test/story?a=1&amp;b=2</link>
            <description><![CDATA[<p>Xin &amp; chào</p>]]></description>
            <pubDate>Mon, 01 Jan 2024 00:00:00 GMT</pubDate>
        </item></channel></rss>"#;
        let items = parse_feed(xml).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "News & updates");
        assert_eq!(items[0].link, "https://example.test/story?a=1&b=2");
        assert_eq!(items[0].description, "<p>Xin &amp; chào</p>");
    }

    #[test]
    fn parses_atom_links_and_rejects_malformed_or_empty_feeds() {
        let xml = r#"<feed xmlns="http://www.w3.org/2005/Atom"><entry>
            <title>Atom story</title>
            <link href="https://example.test/atom"/>
            <summary>Short summary</summary>
        </entry></feed>"#;
        let items = parse_feed(xml).unwrap();
        assert_eq!(items[0].title, "Atom story");
        assert_eq!(items[0].link, "https://example.test/atom");
        assert_eq!(items[0].description, "Short summary");
        assert!(parse_feed("<rss><channel>").is_err());
        assert!(
            parse_feed("<rss><channel><item><title>Missing link</title></item></channel></rss>")
                .is_err()
        );
    }

    #[test]
    fn limits_large_feeds_to_the_supported_item_count() {
        let entries = (0..MAX_ITEMS + 10)
            .map(|index| {
                format!(
                    "<item><title>Story {index}</title><link>https://example.test/{index}</link></item>"
                )
            })
            .collect::<String>();
        let xml = format!("<rss><channel>{entries}</channel></rss>");
        assert_eq!(parse_feed(&xml).unwrap().len(), MAX_ITEMS);
    }

    #[test]
    fn bing_thumbnail_url_follows_the_spec() {
        use crate::i18n::Language;
        // Vietnamese market, no keyword: q is just the encoded headline (no leading `+`).
        let url = bing_thumb_url(Language::Vi, "", "Chủ tịch gặp doanh nghiệp");
        assert!(
            url.starts_with(
                "https://th.bing.com/th?mkt=vi-VN&form=HDRSC3&freshness=Week&setlang=vi&q="
            ),
            "unexpected URL: {url}"
        );
        assert!(!url.contains("q=+"), "empty keyword must not leave a stray `+`: {url}");
        // encodeURIComponent semantics: ASCII head intact, space -> %20,
        // non-ASCII UTF-8 bytes percent-encoded, unreserved symbols kept.
        let encoded = encode_uri_component("Chủ tịch gặp doanh nghiệp");
        assert!(encoded.starts_with("Ch"), "ASCII head must be intact: {encoded}");
        assert!(encoded.contains("%20"), "space must be %20, not +: {encoded}");
        assert!(encoded.contains("%E1"), "UTF-8 lead byte must be percent-encoded: {encoded}");
        assert_eq!(
            encode_uri_component("a-b_c.d!~*'()"),
            "a-b_c.d!~*'()",
            "unreserved characters must stay literal"
        );
        // With a keyword: q = keyword + `+` + encoded headline.
        let url2 = bing_thumb_url(Language::Vi, "football", "Trận chung kết");
        assert!(
            url2.contains("&q=football+Tr"),
            "keyword must be followed by `+` then the encoded headline: {url2}"
        );
        assert!(
            url2.contains("%20"),
            "ASCII spaces in the headline must encode to %20: {url2}"
        );
        // English market mapping.
        let url3 = bing_thumb_url(Language::En, "", "Hello world");
        assert!(
            url3.starts_with("https://th.bing.com/th?mkt=en-US"),
            "en-US expected: {url3}"
        );
        assert!(
            url3.ends_with("&q=Hello%20world"),
            "ASCII space must encode to %20: {url3}"
        );
    }
}
