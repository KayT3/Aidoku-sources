use aidoku::{
	Chapter, ContentRating, Manga, MangaStatus, Viewer,
	alloc::{String, Vec, vec},
	imports::html::Html,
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

/// Descriptions and novel chapters are html, made up of `<p>` paragraphs.
fn html_to_text(html: &str) -> Option<String> {
	let document = Html::parse(html).ok()?;
	let paragraphs = document
		.select("p")
		.map(|elements| {
			elements
				.filter_map(|element| element.text())
				.map(|text| text.trim().into())
				.filter(|text: &String| !text.is_empty())
				.collect::<Vec<_>>()
				.join("\n\n")
		})
		.filter(|text| !text.is_empty());

	paragraphs
		.or_else(|| document.select_first("body").and_then(|body| body.text()))
		.map(|text| text.trim().into())
		.filter(|text: &String| !text.is_empty())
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
			self.description.as_deref().and_then(html_to_text),
			self.alternative_names.filter(|names| !names.is_empty()),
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
		manga.authors = self.author.filter(|a| !a.is_empty()).map(|a| vec![a]);
		manga.artists = self.studio.filter(|s| !s.is_empty()).map(|s| vec![s]);
		manga.status = parse_status(self.status.as_deref());
		manga.viewer = parse_viewer(&self.series_type);
		manga.content_rating = ContentRating::NSFW;
		manga.tags = Some(tags);
	}
}

impl ChapterEntry {
	pub fn into_chapter(self, series_slug: &str) -> Chapter {
		// names look like "Chapter 21.5", but can also be "Prologue" or similar
		let chapter_number = self
			.chapter_name
			.split_whitespace()
			.next_back()
			.and_then(|number| number.parse::<f32>().ok());
		let title = self
			.chapter_title
			.filter(|title| !title.is_empty())
			.or_else(|| {
				chapter_number
					.is_none()
					.then(|| self.chapter_name.trim().into())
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
	/// Novel chapters are html strings, converted here into plain text.
	///
	/// ponytail: drops bold/italics from the html. Port the markdown converter
	/// from en.novelfire if that formatting turns out to matter.
	pub fn text(&self) -> Option<String> {
		self.chapter_content.as_deref().and_then(html_to_text)
	}
}
