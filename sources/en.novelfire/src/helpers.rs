use crate::BASE_URL;
use aidoku::{
	Chapter, ContentRating, FilterValue, Manga, MangaStatus, Result,
	alloc::{String, Vec, string::ToString},
	helpers::uri::QueryParameters,
	imports::{
		html::{Document, Element, Html, Kind},
		net::Request,
		std::parse_date,
	},
	prelude::*,
};
use serde::Deserialize;

/// Maps the order of the sort filter options to the site's `order` parameter.
const SORT_IDS: &[&str] = &[
	"update",
	"latest",
	"popular",
	"rating",
	"title",
	"titlereverse",
];

#[derive(Deserialize)]
struct WpRendered {
	rendered: String,
}

#[derive(Deserialize)]
struct WpPostContent {
	content: WpRendered,
}

#[derive(Deserialize)]
struct WpPostCategories {
	categories: Vec<i64>,
}

#[derive(Deserialize)]
struct WpCategory {
	slug: String,
}

pub enum DeepLinkTarget {
	Manga(String),
	Chapter {
		manga_key: Option<String>,
		chapter_key: String,
	},
}

pub fn request_html(url: &str) -> Result<Document> {
	Ok(Request::get(url)?.html()?)
}

pub fn build_novel_url(key: &str) -> String {
	format!("{BASE_URL}/novel/{key}/")
}

pub fn build_listing_url(listing_id: &str, page: i32) -> String {
	let order = match listing_id {
		"latest" => "update",
		_ => "popular",
	};
	let mut qs = QueryParameters::new();
	qs.push("order", Some(order));
	if page > 1 {
		qs.push("page", Some(&page.to_string()));
	}
	format!("{BASE_URL}/novel/?{qs}")
}

/// Builds a search or filtered archive URL. The site combines a search term
/// with archive filters on the search page, and paginates it under `/page/N/`.
pub fn build_search_url(query: Option<&str>, filters: Vec<FilterValue>, page: i32) -> String {
	let query = query.map(str::trim).filter(|query| !query.is_empty());

	let mut qs = QueryParameters::new();
	if let Some(query) = query {
		qs.push("s", Some(query));
	}

	let mut order: Option<String> = None;
	let mut status: Option<String> = None;

	for filter in filters {
		match filter {
			FilterValue::Sort { index, .. } => {
				if let Some(id) = SORT_IDS.get(index as usize) {
					order = Some((*id).to_string());
				}
			}
			FilterValue::Select { id, value } => {
				if id == "status" && !value.is_empty() {
					status = Some(value);
				}
			}
			FilterValue::MultiSelect { id, included, .. } => {
				let param = match id.as_str() {
					"categories" | "genres" | "genre[]" => "genre[]",
					"types" | "type" | "type[]" => "type[]",
					_ => continue,
				};
				for value in &included {
					qs.push(param, Some(value));
				}
			}
			_ => {}
		}
	}

	if let Some(order) = order {
		qs.push("order", Some(&order));
	}
	if let Some(status) = status {
		qs.push("status", Some(&status));
	}

	let path = if query.is_some() {
		if page > 1 {
			format!("{BASE_URL}/page/{page}/")
		} else {
			format!("{BASE_URL}/")
		}
	} else {
		if page > 1 {
			qs.push("page", Some(&page.to_string()));
		}
		format!("{BASE_URL}/novel/")
	};

	if qs.is_empty() {
		path
	} else {
		format!("{path}?{qs}")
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
	if host != "lightnovelworld.net" && host != "www.lightnovelworld.net" {
		return None;
	}

	let path = rest.split(['?', '#']).next().unwrap_or(rest);
	let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

	match segments.as_slice() {
		["novel", slug] if !slug.is_empty() => Some(DeepLinkTarget::Manga((*slug).to_string())),
		[slug] if slug.contains("-chapter-") => Some(DeepLinkTarget::Chapter {
			manga_key: None,
			chapter_key: (*slug).to_string(),
		}),
		["novel", slug, chapter] if !slug.is_empty() && chapter.contains("-chapter-") => {
			Some(DeepLinkTarget::Chapter {
				manga_key: Some((*slug).to_string()),
				chapter_key: (*chapter).to_string(),
			})
		}
		_ => None,
	}
}

fn parse_novel_key_from_url(url: &str) -> Option<String> {
	let path = url
		.split(['?', '#'])
		.next()
		.unwrap_or(url)
		.trim_end_matches('/');
	let mut parts = path.rsplit('/');
	let slug = parts.next()?;
	let parent = parts.next()?;
	if parent == "novel" && !slug.is_empty() {
		Some(slug.to_string())
	} else {
		None
	}
}

fn parse_chapter_key_from_url(url: &str) -> Option<String> {
	let path = url
		.split(['?', '#'])
		.next()
		.unwrap_or(url)
		.trim_end_matches('/');
	let slug = path.rsplit('/').next()?;
	if slug.is_empty() {
		None
	} else {
		Some(slug.to_string())
	}
}

/// Resolves a root-level chapter URL's slug to its novel's WP category slug.
pub fn resolve_chapter_manga_key(chapter_key: &str) -> Result<Option<String>> {
	let mut qs = QueryParameters::new();
	qs.push("slug", Some(chapter_key));
	qs.push("_fields", Some("categories"));
	let url = format!("{BASE_URL}/wp-json/wp/v2/posts?{qs}");
	let posts: Vec<WpPostCategories> = Request::get(&url)?.send()?.get_json_owned()?;
	let Some(post) = posts.into_iter().next() else {
		return Ok(None);
	};
	let Some(&category_id) = post.categories.first() else {
		return Ok(None);
	};
	let url = format!("{BASE_URL}/wp-json/wp/v2/categories/{category_id}?_fields=slug");
	let category: WpCategory = Request::get(&url)?.send()?.get_json_owned()?;
	Ok(Some(category.slug))
}

pub fn content_rating_from_tags(tags: &[String]) -> ContentRating {
	const NSFW_TAGS: &[&str] = &["Adult", "Mature"];
	const LITE_TAGS: &[&str] = &["Smut", "Ecchi", "Yaoi", "Yuri"];
	if tags.iter().any(|tag| NSFW_TAGS.contains(&tag.as_str())) {
		ContentRating::NSFW
	} else if tags.iter().any(|tag| LITE_TAGS.contains(&tag.as_str())) {
		ContentRating::Suggestive
	} else {
		ContentRating::Safe
	}
}

fn parse_list_item(item: &Element) -> Option<Manga> {
	let link = item
		.select_first("h2 a[href]")
		.or_else(|| item.select_first("h2 a"))?;
	let href = link.attr("abs:href").or_else(|| link.attr("href"))?;
	let key = parse_novel_key_from_url(&href)?;
	let title = link
		.text()
		.map(|text| text.trim().to_string())
		.filter(|text| !text.is_empty())
		.or_else(|| link.attr("title"))?;
	let cover = item.select_first(".mdthumb img").and_then(|img| {
		img.attr("abs:src")
			.or_else(|| img.attr("abs:data-src"))
			.or_else(|| img.attr("src"))
			.or_else(|| img.attr("data-src"))
	});
	Some(Manga {
		key,
		title,
		cover,
		url: Some(href),
		..Default::default()
	})
}

pub fn parse_list_results(html: &Document) -> (Vec<Manga>, bool) {
	let Some(items) = html.select(".listupd article.maindet") else {
		return (Vec::new(), false);
	};
	let entries = items
		.into_iter()
		.filter_map(|item| parse_list_item(&item))
		.collect();
	let has_next_page = html.select_first("a.next.page-numbers").is_some()
		|| html.select_first(".hpage a.r").is_some()
		|| html.select_first("a[rel=next]").is_some();
	(entries, has_next_page)
}

fn parse_status(html: &Document) -> MangaStatus {
	let Some(status) = html
		.select_first(".sertostat span")
		.and_then(|el| el.text())
	else {
		return MangaStatus::Unknown;
	};
	match status.trim().to_ascii_lowercase().as_str() {
		"ongoing" => MangaStatus::Ongoing,
		"completed" => MangaStatus::Completed,
		"hiatus" => MangaStatus::Hiatus,
		"cancelled" | "canceled" | "dropped" => MangaStatus::Cancelled,
		_ => MangaStatus::Unknown,
	}
}

pub fn fill_manga_details(html: &Document, mut manga: Manga) -> Result<Manga> {
	let Some(info) = html.select_first(".sertoinfo") else {
		bail!("novel info not found");
	};
	let Some(title) = info.select_first(".entry-title").and_then(|el| el.text()) else {
		bail!("title not found");
	};
	let title = title.trim();
	if title.is_empty() {
		bail!("title not found");
	}
	manga.title = title.to_string();

	let mut authors = Vec::new();
	if let Some(rows) = html.select(".sertoauth .serl") {
		for row in rows {
			let is_author = row
				.select_first(".sername")
				.and_then(|el| el.text())
				.is_some_and(|name| name.trim().eq_ignore_ascii_case("Author"));
			if !is_author {
				continue;
			}
			let Some(value) = row.select_first(".serval") else {
				continue;
			};
			if let Some(links) = value.select("a") {
				for link in links {
					if let Some(text) = link.text() {
						let text = text.trim();
						if !text.is_empty() {
							authors.push(text.to_string());
						}
					}
				}
			} else if let Some(text) = value.text() {
				let text = text.trim();
				if !text.is_empty() {
					authors.push(text.to_string());
				}
			}
		}
	}
	if !authors.is_empty() {
		manga.authors = Some(authors);
	}

	let tags: Vec<String> = html
		.select(".sertogenre a")
		.map(|tags| {
			tags.filter_map(|el| el.text())
				.map(|text| text.trim().to_string())
				.filter(|text| !text.is_empty())
				.collect()
		})
		.unwrap_or_default();
	if !tags.is_empty() {
		manga.content_rating = content_rating_from_tags(&tags);
		manga.tags = Some(tags);
	} else {
		manga.content_rating = ContentRating::Unknown;
	}

	manga.status = parse_status(html);

	manga.description = html
		.select_first(".sersys")
		.and_then(|el| el.text())
		.map(|text| {
			let text = text.trim();
			let text = text.strip_prefix("Synopsis").unwrap_or(text);
			text.trim_start_matches(':')
				.trim()
				.replace("Show More", "")
				.trim()
				.to_string()
		})
		.filter(|text| !text.is_empty());

	manga.cover = html.select_first(".sertothumb img").and_then(|img| {
		img.attr("abs:src")
			.or_else(|| img.attr("abs:data-src"))
			.or_else(|| img.attr("src"))
			.or_else(|| img.attr("data-src"))
	});

	manga.url = Some(build_novel_url(&manga.key));

	Ok(manga)
}

fn parse_chapter_number(text: &str) -> Option<f32> {
	let text = text.trim();
	let rest = if let Some(pos) = text.find("Ch.") {
		&text[pos + 3..]
	} else {
		let pos = text.find("Chapter")?;
		&text[pos + 7..]
	};
	let rest = rest.trim_start();
	let end = rest
		.find(|c: char| !(c.is_ascii_digit() || c == '.'))
		.unwrap_or(rest.len());
	if end == 0 {
		return None;
	}
	let number = rest[..end].trim_end_matches('.');
	number.parse::<f32>().ok()
}

fn strip_words_marker(title: &str) -> &str {
	let title = title.trim_end();
	if let Some(open) = title.rfind('[') {
		let suffix = &title[open..];
		if suffix.ends_with(']')
			&& suffix.contains("words")
			&& (suffix.contains("...") || suffix.contains('…'))
		{
			return title[..open].trim_end();
		}
	}
	title
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
	let head = text.get(..prefix.len())?;
	if head.eq_ignore_ascii_case(prefix) {
		text.get(prefix.len()..)
	} else {
		None
	}
}

fn strip_chapter_number_prefix(title: &str, number: f32) -> String {
	let title = title.trim();
	let num = format!("{number}");
	let candidates = [format!("Chapter {num}"), format!("Ch. {num}"), num];
	for prefix in &candidates {
		if let Some(rest) = strip_prefix_ignore_case(title, prefix) {
			let accepted = match rest.chars().next() {
				None => true,
				Some(c) => c.is_whitespace() || matches!(c, ':' | '-' | '.' | '–' | '—'),
			};
			if accepted {
				return rest
					.trim_start_matches(|c: char| {
						c.is_whitespace() || matches!(c, ':' | '-' | '.' | '–' | '—')
					})
					.trim()
					.to_string();
			}
		}
	}
	title.to_string()
}

fn clean_chapter_title(title: &str, chapter_number: Option<f32>) -> String {
	let title = strip_words_marker(title.trim());
	let title = if let Some(number) = chapter_number {
		strip_chapter_number_prefix(title, number)
	} else {
		title.trim().to_string()
	};
	title.trim().to_string()
}

fn chapter_from_item(item: &Element) -> Option<Chapter> {
	let link = item.select_first("a[href]")?;
	let href = link.attr("abs:href").or_else(|| link.attr("href"))?;
	let key = parse_chapter_key_from_url(&href)?;
	let chapter_number = item
		.select_first(".epl-num")
		.and_then(|el| el.text())
		.and_then(|text| parse_chapter_number(&text));
	let raw_title = item
		.select_first(".epl-title")
		.and_then(|el| el.text())
		.unwrap_or_default();
	let title = clean_chapter_title(&raw_title, chapter_number);
	let title = (!title.is_empty()).then_some(title);
	let date_uploaded = item
		.select_first(".epl-date")
		.and_then(|el| el.text())
		.and_then(|text| {
			let text = format!("{} 00:00", text.trim());
			parse_date(text, "MMMM d, yyyy HH:mm")
		});
	Some(Chapter {
		key,
		title,
		chapter_number,
		date_uploaded,
		url: Some(href),
		..Default::default()
	})
}

pub fn fetch_chapters(html: &Document) -> Vec<Chapter> {
	let Some(items) = html.select(".eplister ul li") else {
		return Vec::new();
	};
	items
		.into_iter()
		.filter_map(|item| chapter_from_item(&item))
		.collect()
}

pub fn fetch_chapter_rendered(chapter_key: &str) -> Result<String> {
	let mut qs = QueryParameters::new();
	qs.push("slug", Some(chapter_key));
	qs.push("_fields", Some("content"));
	let url = format!("{BASE_URL}/wp-json/wp/v2/posts?{qs}");
	let posts: Vec<WpPostContent> = Request::get(&url)?.send()?.get_json_owned()?;
	let Some(post) = posts.into_iter().next() else {
		bail!("chapter not found");
	};
	Ok(post.content.rendered)
}

fn is_words_marker(text: &str) -> bool {
	let text = text.trim();
	text.starts_with('[')
		&& text.ends_with(']')
		&& text.contains("words")
		&& (text.contains("...") || text.contains('…'))
		&& text.len() <= 48
}

fn convert_element_to_markdown(element: &Element, output: &mut String) {
	let nodes = element.child_nodes();

	for node in nodes {
		match node.kind() {
			Kind::TextNode => {
				if let Some(text) = node.text() {
					let trimmed = text.trim();
					let is_scene_break = trimmed.len() >= 3
						&& (trimmed.chars().all(|c| c == '-') || trimmed.chars().all(|c| c == '*'));
					if is_scene_break {
						output.push_str(&text);
					} else {
						output.push_str(&text.replace('*', r"\*").replace('-', r"\-"));
					}
				}
			}
			Kind::Element => {
				let el = Element::try_from(node).unwrap();
				convert_tag_to_markdown(&el, output);
			}
			_ => (),
		}
	}
}

fn convert_tag_to_markdown(element: &Element, output: &mut String) {
	let tag = element.tag_name().unwrap_or_default();

	match tag.as_str() {
		"p" => {
			convert_element_to_markdown(element, output);
			output.push_str("\n\n");
		}
		"br" => {
			output.push_str("  \n");
		}
		"h1" => {
			output.push_str("# ");
			convert_element_to_markdown(element, output);
			output.push_str("\n\n");
		}
		"h2" => {
			output.push_str("## ");
			convert_element_to_markdown(element, output);
			output.push_str("\n\n");
		}
		"h3" => {
			output.push_str("### ");
			convert_element_to_markdown(element, output);
			output.push_str("\n\n");
		}
		"h4" => {
			output.push_str("#### ");
			convert_element_to_markdown(element, output);
			output.push_str("\n\n");
		}
		"h5" => {
			output.push_str("##### ");
			convert_element_to_markdown(element, output);
			output.push_str("\n\n");
		}
		"h6" => {
			output.push_str("###### ");
			convert_element_to_markdown(element, output);
			output.push_str("\n\n");
		}
		"strong" | "b" => {
			output.push_str("**");
			convert_element_to_markdown(element, output);
			output.push_str("**");
		}
		"em" | "i" => {
			output.push('*');
			convert_element_to_markdown(element, output);
			output.push('*');
		}
		"u" => {
			output.push_str("__");
			convert_element_to_markdown(element, output);
			output.push_str("__");
		}
		"s" | "strike" | "del" => {
			output.push_str("~~");
			convert_element_to_markdown(element, output);
			output.push_str("~~");
		}
		_ => {
			convert_element_to_markdown(element, output);
		}
	}
}

pub fn extract_chapter_text(rendered: &str) -> Result<String> {
	let html = Html::parse_fragment(rendered)?;
	let Some(container) = html
		.select_first("div.novel-content")
		.or_else(|| html.select_first("#arrticle"))
	else {
		bail!("chapter content not found");
	};
	if let Some(elements) = container.select("script, style") {
		elements.for_each(Element::remove);
	}
	if let Some(paragraphs) = container.select("p") {
		for paragraph in paragraphs {
			if paragraph.text().is_some_and(|text| is_words_marker(&text)) {
				paragraph.remove();
			}
		}
	}
	let mut text = String::new();
	convert_element_to_markdown(&container, &mut text);
	let mut cleaned = String::new();
	for line in text.lines() {
		if is_words_marker(line) {
			continue;
		}
		cleaned.push_str(line);
		cleaned.push('\n');
	}
	let text = cleaned.trim().to_string();
	if text.is_empty() {
		bail!("chapter text not found");
	}
	Ok(text)
}
