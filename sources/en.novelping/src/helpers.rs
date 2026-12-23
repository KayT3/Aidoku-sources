use crate::{
	BASE_URL,
	markdown::html_to_markdown,
	models::{ChapterEntry, ChapterFragmentResponse, ChapterListResponse},
};
use aidoku::{
	Chapter, ContentRating, FilterValue, Manga, MangaStatus, Result,
	alloc::{String, Vec, format, string::ToString},
	helpers::uri::QueryParameters,
	imports::{
		html::{Document, Element, Html},
		net::Request,
	},
	prelude::*,
};
use serde::de::DeserializeOwned;

pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

const LOCKED_MESSAGE: &str =
	"This chapter is locked on NovelPing and requires an account with coins to unlock";

/// Matches the order of the sort filter options in `res/filters.json`.
const SORT_IDS: &[&str] = &[
	"LASTEST", "NEW", "ALL_TIME", "POPULAR", "RATING", "CHAPTERS",
];
const DEFAULT_SORT_INDEX: usize = 3;

pub enum DeepLinkTarget {
	Manga(String),
	Chapter {
		manga_key: String,
		chapter_key: String,
	},
}

pub fn request_html(url: &str) -> Result<Document> {
	Ok(Request::get(url)?.header("User-Agent", USER_AGENT).html()?)
}

fn request_text(url: &str) -> Result<String> {
	Request::get(url)?
		.header("User-Agent", USER_AGENT)
		.send()?
		.get_string()
}

fn request_json<T: DeserializeOwned>(url: &str) -> Result<T> {
	Request::get(url)?
		.header("User-Agent", USER_AGENT)
		.header("Accept", "application/json, text/plain, */*")
		.header("X-Requested-With", "XMLHttpRequest")
		.header("Referer", "https://novelping.com/")
		.json_owned::<T>()
}

pub fn build_novel_url(key: &str) -> String {
	format!("{BASE_URL}/book/{key}")
}

pub fn build_chapter_url(manga_key: &str, chapter_key: &str) -> String {
	format!("{BASE_URL}/book/{manga_key}/{chapter_key}")
}

pub fn build_listing_url(listing_id: &str, page: i32) -> String {
	let sort = match listing_id {
		"hot" | "updates" | "complete" | "popular" => listing_id,
		_ => "popular",
	};
	if page > 1 {
		format!("{BASE_URL}/sort/{sort}?page={page}")
	} else {
		format!("{BASE_URL}/sort/{sort}")
	}
}

fn range_value(value: f32) -> String {
	if value == (value as i64) as f32 {
		format!("{}", value as i64)
	} else {
		format!("{value}")
	}
}

/// Builds a `/search` URL from the query, filters, and page. Default filter
/// values are omitted, and `advanced=1` is added when an advanced filter is
/// actually set.
pub fn build_search_url(query: Option<&str>, filters: Vec<FilterValue>, page: i32) -> String {
	let query = query.map(str::trim).filter(|query| !query.is_empty());

	let mut sort: Option<&'static str> = None;
	let mut status: Option<String> = None;
	let mut language: Option<String> = None;
	let mut genres: Vec<String> = Vec::new();
	let mut genres_exclude: Vec<String> = Vec::new();
	let mut author: Option<String> = None;
	let mut author_exclude: Option<String> = None;
	let mut min_chapters: Option<String> = None;
	let mut max_chapters: Option<String> = None;
	let mut start_year: Option<String> = None;
	let mut end_year: Option<String> = None;
	let mut genre_mode: Option<String> = None;
	let mut advanced_used = false;

	for filter in filters {
		match filter {
			FilterValue::Sort { index, .. } => {
				if let Some(id) = SORT_IDS.get(index as usize)
					&& index as usize != DEFAULT_SORT_INDEX
				{
					sort = Some(id);
				}
			}
			FilterValue::Select { id, value } => {
				let value = value.trim();
				if value.is_empty() {
					continue;
				}
				match id.as_str() {
					"status" if !value.eq_ignore_ascii_case("all") => {
						status = Some(value.to_string());
						advanced_used = true;
					}
					"language" if !value.eq_ignore_ascii_case("ALL") => {
						language = Some(value.to_string());
						advanced_used = true;
					}
					"genre_mode" if !value.eq_ignore_ascii_case("AND") => {
						genre_mode = Some(value.to_string());
						advanced_used = true;
					}
					_ => {}
				}
			}
			FilterValue::MultiSelect {
				id,
				included,
				excluded,
			} => {
				if id != "genres" {
					continue;
				}
				for value in included {
					let value = value.trim();
					if !value.is_empty() {
						genres.push(value.to_ascii_uppercase());
						advanced_used = true;
					}
				}
				for value in excluded {
					let value = value.trim();
					if !value.is_empty() {
						genres_exclude.push(value.to_ascii_uppercase());
						advanced_used = true;
					}
				}
			}
			FilterValue::Text { id, value } => {
				let value = value.trim();
				if value.is_empty() {
					continue;
				}
				match id.as_str() {
					"author" => {
						author = Some(value.to_string());
						advanced_used = true;
					}
					"author_exclude" => {
						author_exclude = Some(value.to_string());
						advanced_used = true;
					}
					_ => {}
				}
			}
			FilterValue::Range { id, from, to } => match id.as_str() {
				"chapters" => {
					if let Some(from) = from {
						min_chapters = Some(range_value(from));
						advanced_used = true;
					}
					if let Some(to) = to {
						max_chapters = Some(range_value(to));
						advanced_used = true;
					}
				}
				"year" => {
					if let Some(from) = from {
						start_year = Some(range_value(from));
						advanced_used = true;
					}
					if let Some(to) = to {
						end_year = Some(range_value(to));
						advanced_used = true;
					}
				}
				_ => {}
			},
			_ => {}
		}
	}

	let mut qs = QueryParameters::new();
	if let Some(query) = query {
		qs.push("keyword", Some(query));
	}
	if let Some(sort) = sort {
		qs.push("sort", Some(sort));
	}
	if let Some(status) = status.as_deref() {
		qs.push("status", Some(status));
	}
	if let Some(language) = language.as_deref() {
		qs.push("language", Some(language));
	}
	for genre in &genres {
		qs.push("genres", Some(genre.as_str()));
	}
	for genre in &genres_exclude {
		qs.push("genres_exclude", Some(genre.as_str()));
	}
	if let Some(author) = author.as_deref() {
		qs.push("author", Some(author));
	}
	if let Some(author) = author_exclude.as_deref() {
		qs.push("author_exclude", Some(author));
	}
	if let Some(value) = min_chapters.as_deref() {
		qs.push("min_chapters", Some(value));
	}
	if let Some(value) = max_chapters.as_deref() {
		qs.push("max_chapters", Some(value));
	}
	if let Some(value) = start_year.as_deref() {
		qs.push("start_year", Some(value));
	}
	if let Some(value) = end_year.as_deref() {
		qs.push("end_year", Some(value));
	}
	if let Some(mode) = genre_mode.as_deref() {
		qs.push("genre_mode", Some(mode));
	}
	if page > 1 {
		qs.push("page", Some(&page.to_string()));
	}
	if advanced_used {
		qs.push("advanced", Some("1"));
	}

	if qs.is_empty() {
		format!("{BASE_URL}/search")
	} else {
		format!("{BASE_URL}/search?{qs}")
	}
}

pub fn parse_deep_link_target(url: &str) -> Option<DeepLinkTarget> {
	let without_scheme = url
		.strip_prefix("https://")
		.or_else(|| url.strip_prefix("http://"))
		.unwrap_or(url);
	let (host, rest) = without_scheme
		.split_once('/')
		.unwrap_or((without_scheme, ""));
	let host = host.split(':').next().unwrap_or(host);
	if !host.eq_ignore_ascii_case("novelping.com")
		&& !host.eq_ignore_ascii_case("www.novelping.com")
	{
		return None;
	}

	let path = rest.split(['?', '#']).next().unwrap_or(rest);
	let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

	match segments.as_slice() {
		["book", slug] => Some(DeepLinkTarget::Manga((*slug).to_string())),
		["book", slug, chapter] => Some(DeepLinkTarget::Chapter {
			manga_key: (*slug).to_string(),
			chapter_key: (*chapter).to_string(),
		}),
		_ => None,
	}
}

fn url_path(url: &str) -> &str {
	let path = if let Some(idx) = url.find("://") {
		let after = &url[idx + 3..];
		after.find('/').map(|i| &after[i..]).unwrap_or("")
	} else {
		url
	};
	path.split(['?', '#']).next().unwrap_or(path)
}

fn parse_book_slug(url: &str) -> Option<String> {
	let path = url_path(url);
	let mut segments = path.split('/').filter(|s| !s.is_empty());
	while let Some(segment) = segments.next() {
		if segment == "book" {
			let slug = segments.next()?;
			return (!slug.is_empty()).then(|| slug.to_string());
		}
	}
	None
}

pub fn content_rating_from_tags(tags: &[String]) -> ContentRating {
	const NSFW_TAGS: &[&str] = &["adult", "mature", "smut", "explicit"];
	const SUGGESTIVE_TAGS: &[&str] = &["ecchi", "yaoi", "yuri"];
	if tags
		.iter()
		.any(|tag| NSFW_TAGS.iter().any(|t| tag.eq_ignore_ascii_case(t)))
	{
		ContentRating::NSFW
	} else if tags
		.iter()
		.any(|tag| SUGGESTIVE_TAGS.iter().any(|t| tag.eq_ignore_ascii_case(t)))
	{
		ContentRating::Suggestive
	} else {
		ContentRating::Safe
	}
}

fn parse_list_item(item: &Element) -> Option<Manga> {
	let title_heading = item.select_first("h3.novel-title")?;
	let link = title_heading
		.select_first("a[href]")
		.or_else(|| title_heading.select_first("a"))?;
	let href = link
		.attr("abs:href")
		.or_else(|| link.attr("href"))
		.map(|href| href.trim().to_string())
		.filter(|href| !href.is_empty())?;
	let key = parse_book_slug(&href)?;
	let title = link
		.text()
		.map(|text| text.trim().to_string())
		.filter(|text| !text.is_empty())
		.or_else(|| {
			link.attr("title")
				.map(|text| text.trim().to_string())
				.filter(|text| !text.is_empty())
		})
		.or_else(|| {
			title_heading
				.attr("title")
				.map(|text| text.trim().to_string())
				.filter(|text| !text.is_empty())
		})?;
	let cover = item
		.select_first("img.cover")
		.or_else(|| item.select_first(".cover img"))
		.or_else(|| item.select_first("img"))
		.and_then(|img| {
			img.attr("abs:src")
				.or_else(|| img.attr("src"))
				.or_else(|| img.attr("abs:data-src"))
				.or_else(|| img.attr("data-src"))
		})
		.map(|src| src.trim().to_string())
		.filter(|src| !src.is_empty());

	Some(Manga {
		key,
		title,
		cover,
		url: Some(href),
		..Default::default()
	})
}

pub fn parse_list_results(html: &Document) -> (Vec<Manga>, bool) {
	let entries = html
		.select(".row")
		.map(|rows| rows.filter_map(|row| parse_list_item(&row)).collect())
		.unwrap_or_default();
	let has_next_page = html
		.select_first(".pagination li.next:not(.disabled) a[href]")
		.is_some();
	(entries, has_next_page)
}

fn meta_content(html: &Document, property: &str) -> Option<String> {
	let selector = format!("meta[property='{property}']");
	html.select_first(selector)?
		.attr("content")
		.map(|content| content.trim().to_string())
		.filter(|content| !content.is_empty())
}

fn normalize_url(url: &str) -> String {
	let url = url.trim();
	if url.starts_with("http://") || url.starts_with("https://") {
		url.to_string()
	} else if url.starts_with("//") {
		format!("https:{url}")
	} else if url.starts_with('/') {
		format!("{BASE_URL}{url}")
	} else {
		format!("{BASE_URL}/{url}")
	}
}

fn parse_status(value: &str) -> MangaStatus {
	let value = value.trim().to_ascii_lowercase();
	if value.contains("ongoing") || value.contains("on-going") || value.contains("on going") {
		MangaStatus::Ongoing
	} else if value.contains("completed") || value.contains("complete") {
		MangaStatus::Completed
	} else if value.contains("hiatus") {
		MangaStatus::Hiatus
	} else if value.contains("cancelled") || value.contains("canceled") || value.contains("dropped")
	{
		MangaStatus::Cancelled
	} else {
		MangaStatus::Unknown
	}
}

fn push_unique_ci(values: &mut Vec<String>, value: &str) {
	let value = value.trim();
	if value.is_empty()
		|| values
			.iter()
			.any(|existing| existing.eq_ignore_ascii_case(value))
	{
		return;
	}
	values.push(value.to_string());
}

fn row_label(row: &Element) -> Option<String> {
	let label = row.select_first("h3")?.text()?;
	let label = label
		.trim()
		.trim_end_matches(':')
		.trim()
		.to_ascii_lowercase();
	(!label.is_empty()).then_some(label)
}

fn row_value_text(row: &Element) -> Option<String> {
	let heading = row
		.select_first("h3")
		.and_then(|heading| heading.text())
		.unwrap_or_default();
	let full = row.text()?;
	let full = full.trim();
	let heading = heading.trim();
	let rest = full.strip_prefix(heading).unwrap_or(full);
	let rest = rest.trim().trim_start_matches(':').trim();
	(!rest.is_empty()).then(|| rest.to_string())
}

fn row_anchor_texts(row: &Element) -> Vec<String> {
	row.select("a")
		.map(|links| {
			links
				.filter_map(|link| link.text())
				.map(|text| text.trim().to_string())
				.filter(|text| !text.is_empty())
				.collect()
		})
		.unwrap_or_default()
}

fn row_chip_texts(row: &Element) -> Vec<String> {
	let mut values = Vec::new();
	if let Some(chips) = row.select("a.meta-chip") {
		for chip in chips {
			if let Some(text) = chip.text() {
				push_unique_ci(&mut values, &text);
			}
		}
	}
	if values.is_empty()
		&& let Some(links) = row.select("a[href]")
	{
		for link in links {
			let href = link.attr("href").unwrap_or_default();
			if (href.contains("/novelping-genres/") || href.contains("/tag/"))
				&& let Some(text) = link.text()
			{
				push_unique_ci(&mut values, &text);
			}
		}
	}
	if values.is_empty()
		&& let Some(value) = row_value_text(row)
	{
		for part in value.split(',') {
			push_unique_ci(&mut values, part);
		}
	}
	values
}

pub fn fill_manga_details(html: &Document, mut manga: Manga) -> Result<Manga> {
	let title = html
		.select_first("h3.title[itemprop=name]")
		.and_then(|el| el.text())
		.map(|text| text.trim().to_string())
		.filter(|text| !text.is_empty())
		.or_else(|| meta_content(html, "og:novel:novel_name"))
		.or_else(|| {
			meta_content(html, "og:title").map(|title| {
				title
					.strip_suffix(" | NovelPing")
					.unwrap_or(&title)
					.trim()
					.to_string()
			})
		})
		.filter(|text| !text.is_empty());
	let Some(title) = title else {
		bail!("title not found");
	};
	manga.title = title;

	manga.cover = meta_content(html, "og:image")
		.or_else(|| {
			html.select_first(".book img")
				.and_then(|img| img.attr("abs:src").or_else(|| img.attr("src")))
		})
		.map(|url| normalize_url(&url))
		.filter(|url| !url.is_empty());

	manga.description = html
		.select_first("#novel-description-content")
		.and_then(|el| el.html())
		.and_then(|html| html_to_markdown(&html))
		.or_else(|| meta_content(html, "og:description"));

	let mut authors: Vec<String> = Vec::new();
	let mut genres: Vec<String> = Vec::new();
	let mut tags: Vec<String> = Vec::new();
	let mut status_text: Option<String> = None;

	if let Some(rows) = html.select("ul.info.info-meta li") {
		for row in rows {
			let Some(label) = row_label(&row) else {
				continue;
			};
			match label.as_str() {
				"author" | "authors" => {
					let values = row_anchor_texts(&row);
					if values.is_empty() {
						if let Some(value) = row_value_text(&row) {
							for part in value.split(',') {
								push_unique_ci(&mut authors, part);
							}
						}
					} else {
						for value in values {
							push_unique_ci(&mut authors, &value);
						}
					}
				}
				"status" => {
					if status_text.is_none() {
						status_text = row_anchor_texts(&row)
							.into_iter()
							.next()
							.or_else(|| row_value_text(&row));
					}
				}
				"genre" | "genres" => {
					for value in row_chip_texts(&row) {
						push_unique_ci(&mut genres, &value);
					}
				}
				"tag" | "tags" => {
					for value in row_chip_texts(&row) {
						push_unique_ci(&mut tags, &value);
					}
				}
				_ => {}
			}
		}
	}

	if authors.is_empty()
		&& let Some(meta_authors) = meta_content(html, "og:novel:author")
	{
		for part in meta_authors.split(',') {
			push_unique_ci(&mut authors, part);
		}
	}
	if !authors.is_empty() {
		manga.authors = Some(authors);
	}

	let mut all_tags: Vec<String> = Vec::new();
	for tag in genres.into_iter().chain(tags) {
		push_unique_ci(&mut all_tags, &tag);
	}
	if all_tags.is_empty()
		&& let Some(meta_genres) = meta_content(html, "og:novel:genre")
	{
		for part in meta_genres.split(',') {
			push_unique_ci(&mut all_tags, part);
		}
	}
	manga.content_rating = content_rating_from_tags(&all_tags);
	if !all_tags.is_empty() {
		manga.tags = Some(all_tags);
	}

	manga.status = meta_content(html, "og:novel:status")
		.or(status_text)
		.as_deref()
		.map(parse_status)
		.unwrap_or(MangaStatus::Unknown);

	manga.url = Some(build_novel_url(&manga.key));

	Ok(manga)
}

fn normalize_spaces(text: &str) -> String {
	let mut output = String::new();
	let mut pending_space = false;
	for ch in text.chars() {
		if ch.is_whitespace() {
			pending_space = true;
			continue;
		}
		if pending_space && !output.is_empty() {
			output.push(' ');
		}
		pending_space = false;
		output.push(ch);
	}
	output
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
	let head = text.get(..prefix.len())?;
	head.eq_ignore_ascii_case(prefix)
		.then(|| &text[prefix.len()..])
}

/// Parses a chapter name such as `Chapter 1: Nightmare Begins` or
/// `Chapter\u{a0}548 The Road So Far` into a chapter number and cleaned title.
fn parse_chapter_title(raw: &str) -> (Option<f32>, String) {
	let normalized = normalize_spaces(raw);
	let Some(after_chapter) = strip_prefix_ignore_case(&normalized, "chapter") else {
		return (None, normalized);
	};
	let after_chapter = after_chapter.trim_start();
	let bytes = after_chapter.as_bytes();
	if bytes.is_empty() || !bytes[0].is_ascii_digit() {
		return (None, normalized);
	}
	let mut end = 0;
	while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b'.') {
		end += 1;
	}
	let number_text = after_chapter[..end].trim_end_matches('.');
	let Ok(number) = number_text.parse::<f32>() else {
		return (None, normalized);
	};
	let title = after_chapter[end..]
		.trim_start_matches(|c: char| {
			c.is_whitespace() || matches!(c, ':' | '-' | '.' | '–' | '—' | '|')
		})
		.trim()
		.to_string();
	(Some(number), title)
}

fn chapter_from_entry(manga_key: &str, entry: ChapterEntry) -> Option<Chapter> {
	let key = {
		let id = entry.chapter_id.trim();
		if !id.is_empty() {
			id.to_string()
		} else {
			let url = entry.url.as_deref()?;
			let path = url_path(url).trim_end_matches('/');
			let last = path.rsplit('/').next()?;
			if last.is_empty() {
				return None;
			}
			last.to_string()
		}
	};
	let (chapter_number, title) = parse_chapter_title(&entry.chapter_name);
	let title = (!title.is_empty()).then_some(title);
	let url = entry
		.url
		.map(|url| url.trim().to_string())
		.filter(|url| !url.is_empty())
		.unwrap_or_else(|| build_chapter_url(manga_key, &key));

	Some(Chapter {
		key,
		title,
		chapter_number,
		url: Some(url),
		locked: entry.premium || entry.platinum,
		..Default::default()
	})
}

pub fn fetch_chapters(manga_key: &str) -> Result<Vec<Chapter>> {
	let mut qs = QueryParameters::new();
	qs.push("novelId", Some(manga_key));
	qs.push("format", Some("json"));
	let url = format!("{BASE_URL}/ajax/chapter-option?{qs}");
	let response: ChapterListResponse = request_json(&url)?;
	if !response.success {
		bail!("failed to load chapter list");
	}
	let mut chapters: Vec<Chapter> = response
		.chapters
		.into_iter()
		.filter_map(|entry| chapter_from_entry(manga_key, entry))
		.collect();
	// The endpoint returns oldest-first, but Aidoku expects newest-first.
	chapters.reverse();
	Ok(chapters)
}

fn has_true_js_flag(raw: &str, key: &str) -> bool {
	let mut rest = raw;
	while let Some(pos) = rest.find(key) {
		let after = &rest[pos + key.len()..];
		let tail: String = after
			.chars()
			.take(80)
			.filter(|c| !c.is_whitespace())
			.collect();
		if tail.starts_with(":true")
			|| tail.starts_with("\":true")
			|| tail.starts_with("=true")
			|| tail.starts_with("\":\"true\"")
		{
			return true;
		}
		rest = after;
	}
	false
}

fn page_is_locked(raw: &str) -> bool {
	has_true_js_flag(raw, "need_buy_chapter")
		|| raw.contains("id=\"btn-buy-chapter\"")
		|| raw.contains("id='btn-buy-chapter'")
}

fn html_is_locked(html: &str) -> bool {
	let lower = html.to_ascii_lowercase();
	lower.contains("id=\"btn-buy-chapter\"")
		|| lower.contains("id='btn-buy-chapter'")
		|| lower.contains("chapter-locked")
		|| lower.contains("chapter-lock")
		|| lower.contains("unlock this chapter")
		|| lower.contains("this chapter is locked")
		|| lower.contains("chapter is locked")
		|| lower.contains("coins to unlock")
		|| lower.contains("login to unlock")
}

fn fetch_chapter_fragment(manga_key: &str, chapter_key: &str) -> Result<ChapterFragmentResponse> {
	let mut qs = QueryParameters::new();
	qs.push("novel_id", Some(manga_key));
	qs.push("chapter_id", Some(chapter_key));
	qs.push("track", Some("0"));
	let url = format!("{BASE_URL}/ajax/chapter-fragment?{qs}");
	let response: ChapterFragmentResponse = request_json(&url)?;
	if response.redirect {
		bail!("chapter is unavailable");
	}
	if !response.success {
		bail!("chapter content not found");
	}
	Ok(response)
}

pub fn fetch_chapter_content(manga_key: &str, chapter_key: &str) -> Result<String> {
	let page_url = build_chapter_url(manga_key, chapter_key);
	if let Ok(raw) = request_text(&page_url) {
		if page_is_locked(&raw) {
			bail!("{LOCKED_MESSAGE}");
		}
		if let Ok(document) = Html::parse_with_url(&raw, &page_url)
			&& let Some(container) = document.select_first("#chr-content")
			&& let Some(content_html) = container.html()
			&& !content_html.trim().is_empty()
		{
			if html_is_locked(&content_html) {
				bail!("{LOCKED_MESSAGE}");
			}
			if let Some(text) = html_to_markdown(&content_html)
				&& !text.trim().is_empty()
			{
				return Ok(text);
			}
		}
	}

	let response = fetch_chapter_fragment(manga_key, chapter_key)?;
	let Some(chapter) = response.chapter else {
		bail!("chapter content not found");
	};
	if chapter.need_buy_chapter == Some(true) {
		bail!("{LOCKED_MESSAGE}");
	}
	if let Some(content_html) = chapter
		.content_html
		.filter(|content| !content.trim().is_empty())
	{
		if html_is_locked(&content_html) {
			bail!("{LOCKED_MESSAGE}");
		}
		if let Some(text) = html_to_markdown(&content_html)
			&& !text.trim().is_empty()
		{
			return Ok(text);
		}
	}

	bail!("chapter content not found");
}

#[cfg(test)]
mod tests {
	use super::*;
	use aidoku::alloc::vec;
	use aidoku_test::aidoku_test;

	#[aidoku_test]
	fn builds_listing_urls() {
		assert_eq!(
			build_listing_url("hot", 1),
			"https://novelping.com/sort/hot"
		);
		assert_eq!(
			build_listing_url("updates", 2),
			"https://novelping.com/sort/updates?page=2"
		);
		assert_eq!(
			build_listing_url("complete", 1),
			"https://novelping.com/sort/complete"
		);
		assert_eq!(
			build_listing_url("popular", 3),
			"https://novelping.com/sort/popular?page=3"
		);
	}

	#[aidoku_test]
	fn builds_search_urls_and_omits_defaults() {
		let defaults = vec![
			FilterValue::Sort {
				id: "sort".into(),
				index: 3,
				ascending: false,
			},
			FilterValue::Select {
				id: "status".into(),
				value: "all".into(),
			},
			FilterValue::Select {
				id: "language".into(),
				value: "ALL".into(),
			},
			FilterValue::Select {
				id: "genre_mode".into(),
				value: "AND".into(),
			},
		];
		assert_eq!(
			build_search_url(Some(" shadow slave "), defaults, 1),
			"https://novelping.com/search?keyword=shadow%20slave"
		);

		let filters = vec![
			FilterValue::Sort {
				id: "sort".into(),
				index: 1,
				ascending: false,
			},
			FilterValue::Select {
				id: "status".into(),
				value: "completed".into(),
			},
			FilterValue::Select {
				id: "language".into(),
				value: "JP".into(),
			},
			FilterValue::MultiSelect {
				id: "genres".into(),
				included: vec!["action".into(), "fantasy".into()],
				excluded: vec!["horror".into()],
			},
			FilterValue::Text {
				id: "author".into(),
				value: "Guiltythree".into(),
			},
			FilterValue::Text {
				id: "author_exclude".into(),
				value: "Someone".into(),
			},
			FilterValue::Range {
				id: "chapters".into(),
				from: Some(100.0),
				to: Some(500.0),
			},
			FilterValue::Range {
				id: "year".into(),
				from: Some(2020.0),
				to: Some(2024.0),
			},
			FilterValue::Select {
				id: "genre_mode".into(),
				value: "OR".into(),
			},
		];
		let url = build_search_url(None, filters, 2);
		assert_eq!(
			url,
			"https://novelping.com/search?sort=NEW&status=completed&language=JP&genres=ACTION&genres=FANTASY&genres_exclude=HORROR&author=Guiltythree&author_exclude=Someone&min_chapters=100&max_chapters=500&start_year=2020&end_year=2024&genre_mode=OR&page=2&advanced=1"
		);
	}

	#[aidoku_test]
	fn parses_deep_links() {
		match parse_deep_link_target("https://novelping.com/book/shadow-slave/") {
			Some(DeepLinkTarget::Manga(key)) => assert_eq!(key, "shadow-slave"),
			_ => panic!("expected manga deep link"),
		}
		match parse_deep_link_target(
			"https://www.novelping.com/book/shadow-slave/chapter-1-nightmare-begins/",
		) {
			Some(DeepLinkTarget::Chapter {
				manga_key,
				chapter_key,
			}) => {
				assert_eq!(manga_key, "shadow-slave");
				assert_eq!(chapter_key, "chapter-1-nightmare-begins");
			}
			_ => panic!("expected chapter deep link"),
		}
		assert!(parse_deep_link_target("https://example.com/book/shadow-slave").is_none());
		assert!(parse_deep_link_target("https://novelping.com/other/shadow-slave").is_none());
	}

	#[aidoku_test]
	fn parses_list_results_and_pagination() {
		let html = r##"
			<ul class="pagination pagination-sm">
				<li class="next disabled"><a href="#">»</a></li>
			</ul>
			<div class="row">
				<div class="col-xs-3"><div><img src="https://images.novelping.com/novel_200_89/shadow-slave.jpg" class="cover" alt="Shadow Slave"></div></div>
				<div class="col-xs-7">
					<div><h3 class="novel-title"><a href="https://novelping.com/book/shadow-slave" title="Shadow Slave">Shadow Slave</a></h3></div>
				</div>
				<div class="col-xs-2"><a href="https://novelping.com/book/shadow-slave/chapter-3278-grand-finale">Chapter 3278: Grand Finale</a></div>
			</div>
			<div class="row"><div class="col-xs-12">No title here</div></div>
		"##;
		let doc = Html::parse_with_url(html, BASE_URL).expect("parse html");
		let (entries, has_next) = parse_list_results(&doc);
		assert!(!has_next);
		assert_eq!(entries.len(), 1);
		assert_eq!(entries[0].key, "shadow-slave");
		assert_eq!(entries[0].title, "Shadow Slave");
		assert_eq!(
			entries[0].cover.as_deref(),
			Some("https://images.novelping.com/novel_200_89/shadow-slave.jpg")
		);
		assert_eq!(
			entries[0].url.as_deref(),
			Some("https://novelping.com/book/shadow-slave")
		);

		let html = r#"
			<ul class="pagination pagination-sm">
				<li class="next"><a href="/sort/popular?page=2">»</a></li>
			</ul>
			<div class="row"><h3 class="novel-title"><a href="/book/other">Other</a></h3></div>
		"#;
		let doc = Html::parse_with_url(html, BASE_URL).expect("parse html");
		let (entries, has_next) = parse_list_results(&doc);
		assert!(has_next);
		assert_eq!(entries.len(), 1);
		assert_eq!(entries[0].key, "other");
		assert_eq!(entries[0].title, "Other");
	}

	#[aidoku_test]
	fn parses_details_with_genres_and_tags() {
		let html = r#"
			<html><head>
				<meta property="og:image" content="https://images.novelping.com/novel/shadow-slave.jpg">
				<meta property="og:novel:status" content="OnGoing">
				<meta property="og:novel:author" content="Guiltythree">
				<meta property="og:novel:genre" content="ACTION,FANTASY">
			</head><body>
				<h3 class="title" itemprop="name">Shadow Slave</h3>
				<div id="novel-description-content" itemprop="description">
					<p>Growing up in poverty, Sunny never expected anything good from life.</p>
					<p>&nbsp;</p>
					<p>Then everything changed.</p>
				</div>
				<ul class="info info-meta">
					<li><h3>Author:</h3><a href="/author/Guiltythree">Guiltythree</a></li>
					<li class="meta-chip-row"><h3>Genre:</h3>
						<a class="meta-chip" href="/novelping-genres/action">Action</a>
						<a class="meta-chip" href="/novelping-genres/fantasy">Fantasy</a>
					</li>
					<li><h3>Status:</h3><a href="/sort/ongoing">Ongoing</a></li>
					<li><h3>Tag:</h3>
						<div class="tag-container meta-chip-row">
							<a class="meta-chip" href="/tag/fantasy">Fantasy</a>
							<a class="meta-chip" href="/tag/acting">Acting</a>
							<a class="meta-chip" href="/tag/sm ut">Smut</a>
						</div>
						<div class="showmore"><a class="btn">See more »</a></div>
					</li>
				</ul>
			</body></html>
		"#;
		let doc = Html::parse_with_url(html, BASE_URL).expect("parse html");
		let manga = fill_manga_details(
			&doc,
			Manga {
				key: "shadow-slave".into(),
				..Default::default()
			},
		)
		.expect("parse details");
		assert_eq!(manga.title, "Shadow Slave");
		assert_eq!(
			manga.cover.as_deref(),
			Some("https://images.novelping.com/novel/shadow-slave.jpg")
		);
		assert_eq!(
			manga.description.as_deref(),
			Some(
				"Growing up in poverty, Sunny never expected anything good from life.\n\nThen everything changed."
			)
		);
		assert_eq!(manga.authors, Some(vec!["Guiltythree".to_string()]));
		assert_eq!(manga.status, MangaStatus::Ongoing);
		assert_eq!(manga.content_rating, ContentRating::NSFW);
		assert_eq!(
			manga.tags,
			Some(vec![
				"Action".to_string(),
				"Fantasy".to_string(),
				"Acting".to_string(),
				"Smut".to_string(),
			])
		);
		assert_eq!(
			manga.url.as_deref(),
			Some("https://novelping.com/book/shadow-slave")
		);
	}

	#[aidoku_test]
	fn parses_chapter_titles_and_locks() {
		assert_eq!(
			parse_chapter_title("Chapter 1 Nightmare Begins"),
			(Some(1.0), "Nightmare Begins".to_string())
		);
		assert_eq!(
			parse_chapter_title("Chapter 3278: Grand Finale"),
			(Some(3278.0), "Grand Finale".to_string())
		);
		assert_eq!(
			parse_chapter_title("Chapter\u{a0}548 The Road So Far"),
			(Some(548.0), "The Road So Far".to_string())
		);
		assert_eq!(
			parse_chapter_title("Prologue"),
			(None, "Prologue".to_string())
		);

		let chapter = chapter_from_entry(
			"shadow-slave",
			ChapterEntry {
				chapter_id: "chapter-5".into(),
				chapter_name: "Chapter 5: A Title".into(),
				url: None,
				premium: true,
				platinum: false,
			},
		)
		.expect("chapter parsed");
		assert_eq!(chapter.key, "chapter-5");
		assert_eq!(chapter.title.as_deref(), Some("A Title"));
		assert_eq!(chapter.chapter_number, Some(5.0));
		assert!(chapter.locked);
		assert_eq!(
			chapter.url.as_deref(),
			Some("https://novelping.com/book/shadow-slave/chapter-5")
		);
	}

	#[aidoku_test]
	fn detects_locked_pages_and_content() {
		assert!(page_is_locked(
			"<script>const chapter = { need_buy_chapter: true };</script>"
		));
		assert!(!page_is_locked(
			"<script>const chapter = { need_buy_chapter: false };</script>"
		));
		assert!(page_is_locked(
			"<button id=\"btn-buy-chapter\">Unlock</button>"
		));
		assert!(html_is_locked("<p>This chapter is locked.</p>"));
		assert!(!html_is_locked("<p>A normal story paragraph.</p>"));
	}

	#[aidoku_test]
	fn derives_content_rating_from_tags() {
		assert_eq!(
			content_rating_from_tags(&["Action".into(), "Adult".into()]),
			ContentRating::NSFW
		);
		assert_eq!(
			content_rating_from_tags(&["Action".into(), "Ecchi".into()]),
			ContentRating::Suggestive
		);
		assert_eq!(
			content_rating_from_tags(&["Action".into(), "Fantasy".into()]),
			ContentRating::Safe
		);
	}
}
