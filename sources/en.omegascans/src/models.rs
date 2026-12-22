use aidoku::{
	Chapter, ContentRating, Manga, MangaStatus, Viewer,
	alloc::{String, Vec, string::ToString, vec},
	imports::html::{Element, Html, Kind},
	prelude::*,
};
use serde::Deserialize;

use crate::BASE_URL;

#[derive(Deserialize)]
pub struct Paginated<T> {
	pub meta: PageMeta,
	pub data: Vec<T>,
}

#[derive(Deserialize)]
pub struct PageMeta {
	pub current_page: i32,
	pub last_page: i32,
}

#[derive(Deserialize)]
pub struct Tag {
	pub name: String,
}

/// A series as returned by the search/listing endpoint.
#[derive(Deserialize)]
pub struct SeriesEntry {
	pub title: String,
	pub series_slug: String,
	pub series_type: String,
	pub thumbnail: Option<String>,
	pub status: Option<String>,
}

/// A series as returned by the details endpoint.
#[derive(Deserialize)]
pub struct SeriesDetails {
	pub id: i32,
	pub title: String,
	pub series_type: String,
	pub thumbnail: Option<String>,
	pub description: Option<String>,
	pub status: Option<String>,
	pub author: Option<String>,
	pub studio: Option<String>,
	pub alternative_names: Option<String>,
	pub tags: Option<Vec<Tag>>,
}

#[derive(Deserialize)]
pub struct ChapterEntry {
	pub chapter_name: String,
	pub chapter_title: Option<String>,
	pub chapter_slug: String,
	pub chapter_thumbnail: Option<String>,
	pub price: Option<i32>,
	pub created_at: String,
}

#[derive(Deserialize)]
pub struct ChapterResponse {
	#[serde(default)]
	pub paywall: bool,
	pub chapter: ChapterContent,
}

#[derive(Deserialize)]
pub struct ChapterContent {
	/// Present for comics.
	pub chapter_data: Option<ChapterData>,
	/// Present for novels.
	pub chapter_content: Option<String>,
}

#[derive(Deserialize)]
pub struct ChapterData {
	#[serde(default)]
	pub images: Vec<String>,
}

fn parse_status(status: Option<&str>) -> MangaStatus {
	match status.unwrap_or_default() {
		"Ongoing" => MangaStatus::Ongoing,
		"Completed" => MangaStatus::Completed,
		"Dropped" | "Canceled" | "Cancelled" => MangaStatus::Cancelled,
		"Hiatus" => MangaStatus::Hiatus,
		_ => MangaStatus::Unknown,
	}
}

/// Novels are read as text, so they get no viewer. Everything else here is
/// vertically scrolling korean webtoons.
fn parse_viewer(series_type: &str) -> Viewer {
	if series_type == "Novel" {
		Viewer::Unknown
	} else {
		Viewer::Webtoon
	}
}

fn clean_metadata(value: Option<String>) -> Option<String> {
	let value = value?;
	let trimmed = value.trim();
	if trimmed.is_empty()
		|| trimmed == "-"
		|| trimmed.eq_ignore_ascii_case("n/a")
		|| trimmed.eq_ignore_ascii_case("null")
	{
		None
	} else {
		Some(trimmed.to_string())
	}
}

/// Incrementally builds markdown while keeping collapsed whitespace from
/// leaking into markup boundaries or blank lines.
struct MarkdownWriter {
	output: String,
	pending_space: bool,
	leading_space: bool,
}

impl MarkdownWriter {
	fn new() -> Self {
		Self {
			output: String::new(),
			pending_space: false,
			leading_space: false,
		}
	}

	fn flush_space(&mut self) {
		if self.pending_space {
			self.pending_space = false;
			if self
				.output
				.chars()
				.next_back()
				.is_some_and(|c| !c.is_whitespace())
			{
				self.output.push(' ');
			}
		}
	}

	fn push_text(&mut self, text: &str) {
		for ch in text.chars() {
			if ch.is_whitespace() || ch == '\u{a0}' {
				self.pending_space = true;
				if self.output.is_empty() {
					self.leading_space = true;
				}
				continue;
			}
			self.flush_space();
			match ch {
				'\\' => self.output.push_str("\\\\"),
				'*' => self.output.push_str("\\*"),
				'_' => self.output.push_str("\\_"),
				'`' => self.output.push_str("\\`"),
				'~' => self.output.push_str("\\~"),
				'<' => self.output.push_str("\\<"),
				'>' => self.output.push_str("\\>"),
				_ => self.output.push(ch),
			}
		}
	}

	fn ensure_block_break(&mut self) {
		self.pending_space = false;
		while self.output.ends_with(' ') {
			self.output.pop();
		}
		if self.output.is_empty() || self.output.ends_with("\n\n") {
			return;
		}
		if self.output.ends_with('\n') {
			self.output.push('\n');
		} else {
			self.output.push_str("\n\n");
		}
	}

	fn push_break(&mut self) {
		self.pending_space = false;
		while self.output.ends_with(' ') {
			self.output.pop();
		}
		if self.output.is_empty() || self.output.ends_with('\n') {
			self.output.push('\n');
		} else {
			self.output.push_str("  \n");
		}
	}

	fn append_wrapped(&mut self, inner: &MarkdownWriter, before: &str, after: &str) {
		if inner.output.is_empty() {
			if inner.leading_space || inner.pending_space {
				self.pending_space = true;
			}
			return;
		}
		if inner.leading_space {
			self.pending_space = true;
		}
		self.flush_space();
		self.output.push_str(before);
		self.output.push_str(&inner.output);
		self.output.push_str(after);
		if inner.pending_space {
			self.pending_space = true;
		}
	}
}

fn write_children(element: &Element, writer: &mut MarkdownWriter) {
	let mut children = element.children();
	for node in element.child_nodes() {
		match node.kind() {
			Kind::TextNode => {
				if let Some(text) = node.text() {
					writer.push_text(&text);
				}
			}
			Kind::Element => {
				if let Some(child) = children.next() {
					write_element(&child, writer);
				}
			}
			_ => {}
		}
	}
}

fn write_inline_wrapped(element: &Element, writer: &mut MarkdownWriter, before: &str, after: &str) {
	let mut inner = MarkdownWriter::new();
	write_children(element, &mut inner);
	writer.append_wrapped(&inner, before, after);
}

fn write_raw_text(element: &Element, output: &mut String) {
	let mut children = element.children();
	for node in element.child_nodes() {
		match node.kind() {
			Kind::TextNode => {
				if let Some(text) = node.text() {
					output.push_str(&text);
				}
			}
			Kind::Element => {
				if let Some(child) = children.next() {
					if child.tag_name().as_deref() == Some("br") {
						output.push('\n');
					} else {
						write_raw_text(&child, output);
					}
				}
			}
			_ => {}
		}
	}
}

fn write_list(element: &Element, writer: &mut MarkdownWriter, ordered: bool) {
	writer.ensure_block_break();
	let mut index = 0usize;
	for child in element.children() {
		if child.tag_name().as_deref() != Some("li") {
			write_element(&child, writer);
			continue;
		}
		index += 1;
		writer.pending_space = false;
		if index > 1 {
			writer.output.push('\n');
		}
		if ordered {
			writer.output.push_str(&format!("{index}. "));
		} else {
			writer.output.push_str("- ");
		}
		let mut inner = MarkdownWriter::new();
		write_children(&child, &mut inner);
		writer.output.push_str(inner.output.trim());
	}
	writer.ensure_block_break();
}

fn write_blockquote(element: &Element, writer: &mut MarkdownWriter) {
	let mut inner = MarkdownWriter::new();
	write_children(element, &mut inner);
	let content = inner.output.trim();
	if content.is_empty() {
		return;
	}
	writer.ensure_block_break();
	for line in content.lines() {
		writer.output.push_str("> ");
		writer.output.push_str(line);
		writer.output.push('\n');
	}
	writer.ensure_block_break();
}

fn write_element(element: &Element, writer: &mut MarkdownWriter) {
	let tag = element.tag_name().unwrap_or_default();
	match tag.as_str() {
		"script" | "style" | "noscript" | "template" | "head" | "title" | "meta" | "link"
		| "iframe" | "svg" | "canvas" => {}
		"br" => writer.push_break(),
		"hr" => {
			writer.ensure_block_break();
			writer.output.push_str("---");
			writer.ensure_block_break();
		}
		"p" | "div" | "section" | "article" | "header" | "footer" | "main" | "aside" | "figure"
		| "figcaption" | "details" | "summary" | "table" | "thead" | "tbody" | "tfoot" | "tr"
		| "dt" | "dd" => {
			writer.ensure_block_break();
			write_children(element, writer);
			writer.ensure_block_break();
		}
		"h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
			let mut inner = MarkdownWriter::new();
			write_children(element, &mut inner);
			let content = inner.output.trim();
			if content.is_empty() {
				return;
			}
			let level = tag
				.as_bytes()
				.get(1)
				.copied()
				.unwrap_or(b'1')
				.saturating_sub(b'0');
			writer.ensure_block_break();
			for _ in 0..level {
				writer.output.push('#');
			}
			writer.output.push(' ');
			writer.output.push_str(content);
			writer.ensure_block_break();
		}
		"strong" | "b" => write_inline_wrapped(element, writer, "**", "**"),
		"em" | "i" => write_inline_wrapped(element, writer, "*", "*"),
		"u" => write_inline_wrapped(element, writer, "__", "__"),
		"s" | "strike" | "del" => write_inline_wrapped(element, writer, "~~", "~~"),
		"code" => {
			let mut inner = String::new();
			write_raw_text(element, &mut inner);
			let content = inner.trim();
			if content.is_empty() {
				return;
			}
			writer.flush_space();
			writer.output.push('`');
			writer.output.push_str(content);
			writer.output.push('`');
		}
		"pre" => {
			let mut inner = String::new();
			write_raw_text(element, &mut inner);
			let content = inner.trim();
			if content.is_empty() {
				return;
			}
			writer.ensure_block_break();
			writer.output.push_str("```\n");
			writer.output.push_str(content);
			if !content.ends_with('\n') {
				writer.output.push('\n');
			}
			writer.output.push_str("```");
			writer.ensure_block_break();
		}
		"blockquote" => write_blockquote(element, writer),
		"ul" => write_list(element, writer, false),
		"ol" => write_list(element, writer, true),
		"a" => {
			let href = element
				.attr("abs:href")
				.or_else(|| element.attr("href"))
				.map(|href| href.trim().to_string())
				.filter(|href| !href.is_empty() && !href.starts_with("javascript:"));
			if let Some(href) = href {
				let mut inner = MarkdownWriter::new();
				write_children(element, &mut inner);
				let after = format!("]({href})");
				writer.append_wrapped(&inner, "[", &after);
			} else {
				write_children(element, writer);
			}
		}
		"img" => {
			let src = element
				.attr("abs:src")
				.or_else(|| element.attr("src"))
				.map(|src| src.trim().to_string())
				.filter(|src| !src.is_empty());
			if let Some(src) = src {
				let alt = element.attr("alt").unwrap_or_default();
				writer.flush_space();
				writer.output.push_str("![");
				writer.output.push_str(alt.trim());
				writer.output.push_str("](");
				writer.output.push_str(&src);
				writer.output.push(')');
			}
		}
		_ => write_children(element, writer),
	}
}

fn clean_markdown(text: &str) -> String {
	let mut result = String::new();
	let mut previous_blank = false;
	for line in text.trim().lines() {
		if line.trim().is_empty() {
			if !previous_blank && !result.is_empty() {
				result.push_str("\n\n");
				previous_blank = true;
			}
			continue;
		}
		if !result.is_empty() && !previous_blank {
			result.push('\n');
		}
		result.push_str(line);
		previous_blank = false;
	}
	result
}

/// Descriptions and novel chapters are HTML, converted to markdown because
/// text pages are rendered as markdown.
fn html_to_markdown(html: &str) -> Option<String> {
	let document = Html::parse_with_url(html, BASE_URL).ok()?;
	let body = document.select_first("body")?;
	let mut writer = MarkdownWriter::new();
	write_children(&body, &mut writer);
	let text = clean_markdown(&writer.output);
	(!text.is_empty()).then_some(text)
}

impl SeriesEntry {
	pub fn into_manga(self) -> Manga {
		Manga {
			url: Some(format!("{BASE_URL}/series/{}", self.series_slug)),
			key: self.series_slug,
			title: self.title,
			cover: self.thumbnail,
			status: parse_status(self.status.as_deref()),
			viewer: parse_viewer(&self.series_type),
			content_rating: ContentRating::NSFW,
			..Default::default()
		}
	}
}

impl SeriesDetails {
	/// Fill in `manga` with the details, keeping its existing key.
	pub fn fill(self, manga: &mut Manga) {
		let mut tags = self
			.tags
			.map(|tags| tags.into_iter().map(|tag| tag.name).collect::<Vec<_>>())
			.unwrap_or_default();
		// so novels are recognizable in a mixed list
		tags.push(self.series_type.clone());

		let description = match (
			self.description.as_deref().and_then(html_to_markdown),
			clean_metadata(self.alternative_names),
		) {
			(Some(description), Some(names)) => {
				Some(format!("{description}\n\nAlt titles: {names}"))
			}
			(description, names) => description.or(names),
		};

		manga.url = Some(format!("{BASE_URL}/series/{}", manga.key));
		manga.title = self.title;
		manga.cover = self.thumbnail;
		manga.description = description;
		manga.authors = clean_metadata(self.author).map(|author| vec![author]);
		manga.artists = clean_metadata(self.studio).map(|studio| vec![studio]);
		manga.status = parse_status(self.status.as_deref());
		manga.viewer = parse_viewer(&self.series_type);
		manga.content_rating = ContentRating::NSFW;
		manga.tags = Some(tags);
	}
}

fn parse_chapter_number(chapter_name: &str) -> Option<f32> {
	const KEYWORD: &[u8] = b"chapter";
	let name = chapter_name.trim();
	let start = name
		.as_bytes()
		.windows(KEYWORD.len())
		.position(|window| window.eq_ignore_ascii_case(KEYWORD))?
		+ KEYWORD.len();
	let rest = name
		.get(start..)?
		.trim_start_matches(|c: char| c.is_whitespace() || c == ':');
	let end = rest
		.find(|c: char| !c.is_ascii_digit() && c != '.')
		.unwrap_or(rest.len());
	let number = rest[..end].trim_end_matches('.');
	if number.is_empty() {
		None
	} else {
		number.parse::<f32>().ok()
	}
}

impl ChapterEntry {
	pub fn into_chapter(self, series_slug: &str) -> Chapter {
		// names look like "Chapter 21.5" or "Chapter 85 - END", but can also
		// be "Prologue", "Season 2", or "Chapter 23.5 [Hiatus]"
		let chapter_number = parse_chapter_number(&self.chapter_name);
		let title = self
			.chapter_title
			.map(|title| title.trim().to_string())
			.filter(|title| !title.is_empty())
			.or_else(|| {
				let name = self.chapter_name.trim();
				(chapter_number.is_none() && !name.is_empty()).then(|| name.to_string())
			});

		Chapter {
			url: Some(format!(
				"{BASE_URL}/series/{series_slug}/{}",
				self.chapter_slug
			)),
			key: self.chapter_slug,
			title,
			chapter_number,
			date_uploaded: chrono::DateTime::parse_from_rfc3339(&self.created_at)
				.ok()
				.map(|date| date.timestamp()),
			thumbnail: self.chapter_thumbnail,
			locked: self.price.unwrap_or_default() > 0,
			..Default::default()
		}
	}
}

impl ChapterContent {
	/// Novel chapters are HTML strings, converted here into markdown.
	pub fn text(&self) -> Option<String> {
		self.chapter_content.as_deref().and_then(html_to_markdown)
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use aidoku::alloc::string::ToString;
	use aidoku_test::aidoku_test;

	#[aidoku_test]
	fn parses_chapter_numbers() {
		assert_eq!(parse_chapter_number("Chapter 155"), Some(155.0));
		assert_eq!(parse_chapter_number(" Chapter 138"), Some(138.0));
		assert_eq!(parse_chapter_number("Chapter  26"), Some(26.0));
		assert_eq!(parse_chapter_number("Chapter 23.5 [Hiatus]"), Some(23.5));
		assert_eq!(parse_chapter_number("Chapter 10.5[Hiatus]"), Some(10.5));
		assert_eq!(parse_chapter_number("Chapter 50.99 [Hiatus]"), Some(50.99));
		assert_eq!(parse_chapter_number("Chapter 85 - END"), Some(85.0));
		assert_eq!(parse_chapter_number("Chapter 0 "), Some(0.0));
		assert_eq!(parse_chapter_number("Season 2 - Chapter 0"), Some(0.0));
		assert_eq!(parse_chapter_number("Season 2"), None);
		assert_eq!(parse_chapter_number("Epilogue"), None);
		assert_eq!(parse_chapter_number("Prologue"), None);
		assert_eq!(parse_chapter_number("Chapter One"), None);
	}

	#[aidoku_test]
	fn converts_chapter_entries() {
		let chapter = ChapterEntry {
			chapter_name: "Chapter 85 - END".into(),
			chapter_title: Some("  Finale  ".into()),
			chapter_slug: "chapter-85-end".into(),
			chapter_thumbnail: Some("https://example.com/thumb.jpg".into()),
			price: Some(12),
			created_at: "2024-01-02T03:04:05+00:00".into(),
		}
		.into_chapter("test-series");
		assert_eq!(chapter.key, "chapter-85-end");
		assert_eq!(
			chapter.url.as_deref(),
			Some("https://omegascans.org/series/test-series/chapter-85-end")
		);
		assert_eq!(chapter.chapter_number, Some(85.0));
		assert_eq!(chapter.title.as_deref(), Some("Finale"));
		assert_eq!(
			chapter.thumbnail.as_deref(),
			Some("https://example.com/thumb.jpg")
		);
		assert!(chapter.date_uploaded.is_some());
		assert!(chapter.locked);

		let entry = |chapter_name: &str, chapter_title: Option<&str>, price| ChapterEntry {
			chapter_name: chapter_name.into(),
			chapter_title: chapter_title.map(Into::into),
			chapter_slug: "chapter-1".into(),
			chapter_thumbnail: None,
			price,
			created_at: "not-a-date".into(),
		};

		let unlocked = entry("Chapter 1", None, Some(0)).into_chapter("test-series");
		assert_eq!(unlocked.chapter_number, Some(1.0));
		assert!(!unlocked.locked);
		let missing_price = entry("Chapter 1", Some("   "), None).into_chapter("test-series");
		assert_eq!(missing_price.chapter_number, Some(1.0));
		assert_eq!(missing_price.title, None);
		assert!(!missing_price.locked);
		assert_eq!(missing_price.date_uploaded, None);

		let prologue = entry("Prologue", None, Some(0)).into_chapter("test-series");
		assert_eq!(prologue.chapter_number, None);
		assert_eq!(prologue.title.as_deref(), Some("Prologue"));
		let trailer = entry("Season 2", Some("  Trailer  "), Some(0)).into_chapter("test-series");
		assert_eq!(trailer.chapter_number, None);
		assert_eq!(trailer.title.as_deref(), Some("Trailer"));
	}

	#[aidoku_test]
	fn fills_series_details() {
		let details = SeriesDetails {
			id: 1,
			title: "Test Series".into(),
			series_type: "Novel".into(),
			thumbnail: Some("https://example.com/cover.jpg".into()),
			description: Some("<p>Hello <strong>world</strong>.</p>".into()),
			status: Some("Ongoing".into()),
			author: Some("-".into()),
			studio: Some("Studio".into()),
			alternative_names: Some("-".into()),
			tags: Some(Vec::from([Tag {
				name: "Drama".into(),
			}])),
		};
		let mut manga = Manga {
			key: "test-series".into(),
			..Default::default()
		};
		details.fill(&mut manga);
		assert_eq!(manga.title, "Test Series");
		assert_eq!(
			manga.url.as_deref(),
			Some("https://omegascans.org/series/test-series")
		);
		assert_eq!(manga.description.as_deref(), Some("Hello **world**."));
		assert_eq!(manga.authors, None);
		assert_eq!(manga.artists, Some(vec!["Studio".to_string()]));
		assert_eq!(manga.status, MangaStatus::Ongoing);
		assert_eq!(manga.viewer, Viewer::Unknown);
		assert_eq!(manga.content_rating, ContentRating::NSFW);
		let tags = manga.tags.expect("tags missing");
		assert_eq!(tags.len(), 2);
		assert_eq!(tags[0], "Drama");
		assert_eq!(tags[1], "Novel");

		let details = SeriesDetails {
			id: 2,
			title: "Alt".into(),
			series_type: "Comic".into(),
			thumbnail: None,
			description: Some("<p>Desc</p>".into()),
			status: None,
			author: Some("Author".into()),
			studio: None,
			alternative_names: Some("  Alt Name  ".into()),
			tags: None,
		};
		let mut manga = Manga {
			key: "alt".into(),
			..Default::default()
		};
		details.fill(&mut manga);
		assert_eq!(
			manga.description.as_deref(),
			Some("Desc\n\nAlt titles: Alt Name")
		);
		assert_eq!(manga.authors, Some(vec!["Author".to_string()]));
		assert_eq!(manga.artists, None);
		assert_eq!(manga.viewer, Viewer::Webtoon);
		assert_eq!(manga.status, MangaStatus::Unknown);
		assert_eq!(manga.tags, Some(vec!["Comic".to_string()]));
	}

	#[aidoku_test]
	fn converts_html_to_markdown() {
		let html = "<p>Hello <strong>bold</strong> and <em>italic</em>.<br>Next line.</p>";
		assert_eq!(
			html_to_markdown(html).as_deref(),
			Some("Hello **bold** and *italic*.  \nNext line.")
		);

		let html = "<style>.hidden { color: red; }</style><script>alert('bad')</script><p>&ldquo;Hello&rdquo; &mdash; world&hellip;<span>&nbsp;</span>end.</p>";
		assert_eq!(
			html_to_markdown(html).as_deref(),
			Some("“Hello” — world… end.")
		);

		let html = "<div>One</div><div>Two<br>Three</div>";
		assert_eq!(
			html_to_markdown(html).as_deref(),
			Some("One\n\nTwo  \nThree")
		);

		let html = "<p>See <a href=\"https://example.com/page\">this link</a>.<br><img src=\"https://example.com/a.png\" alt=\"cover\"></p>";
		assert_eq!(
			html_to_markdown(html).as_deref(),
			Some(
				"See [this link](https://example.com/page).  \n![cover](https://example.com/a.png)"
			)
		);

		let html = "<p>&#42;TLN: note&#42; &amp; _underscore_ ~ `code` &lt;King&gt;</p>";
		assert_eq!(
			html_to_markdown(html).as_deref(),
			Some("\\*TLN: note\\* & \\_underscore\\_ \\~ \\`code\\` \\<King\\>")
		);
	}

	#[aidoku_test]
	fn converts_novel_chapter_content() {
		let content = ChapterContent {
			chapter_data: None,
			chapter_content: Some(
				"<p>First <em>line</em>.</p><p>&nbsp;</p><p>Second<br>line.</p>".into(),
			),
		};
		assert_eq!(
			content.text().as_deref(),
			Some("First *line*.\n\nSecond  \nline.")
		);

		let empty = ChapterContent {
			chapter_data: None,
			chapter_content: Some(" <p>&nbsp;</p> ".into()),
		};
		assert_eq!(empty.text(), None);
	}
}
