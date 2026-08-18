use crate::BASE_URL;
use aidoku::{
	Chapter, ContentRating, FilterValue, Manga, MangaStatus, Result,
	alloc::{String, Vec, string::ToString},
	helpers::uri::QueryParameters,
	imports::{
		html::{Document, Element, Kind},
		net::Request,
		std::parse_date,
	},
	prelude::*,
};
use serde::Deserialize;

/// Matches the order of the sort filter options.
const SORT_IDS: &[&str] = &[
	"date",
	"rank-top",
	"rating-score-top",
	"review",
	"comment",
	"bookmark",
	"today-view",
	"monthly-view",
	"total-view",
	"chapter-count-most",
	"abc",
	"cba",
];

#[derive(Deserialize)]
pub struct Tag {
	pub id: i32,
	pub name: String,
}

#[derive(Deserialize)]
struct TagsResponse {
	data: Vec<Tag>,
}

pub fn request_html(url: &str) -> Result<Document> {
	Ok(Request::get(url)?.html()?)
}

pub fn build_novel_url(key: &str) -> String {
	format!("{BASE_URL}/book/{key}")
}

pub fn build_chapter_url(manga_key: &str, chapter_key: &str) -> String {
	format!("{BASE_URL}/book/{manga_key}/{chapter_key}")
}

pub fn build_chapter_list_url(manga_key: &str) -> String {
	format!("{BASE_URL}/book/{manga_key}/chapters?page1=&sort_by=desc")
}

pub fn build_listing_url(sort: &str, status: &str, page: i32) -> String {
	format!("{BASE_URL}/genre-all/sort-{sort}/status-{status}/all-novel?page={page}")
}

/// Builds a url for the site's advanced search.
///
/// Every one of the scalar parameters has to be present or the endpoint
/// returns no results at all, so each one falls back to the site's default.
pub fn build_adv_search_url(filters: Vec<FilterValue>, page: i32) -> String {
	let mut sort = "date".to_string();
	let mut ctgcon = "and".to_string();
	let mut tagcon = "and".to_string();
	let mut totalchapter = "0".to_string();
	let mut ratcon = "min".to_string();
	let mut rating = "0".to_string();
	let mut status = "-1".to_string();

	// selected genres and tags are repeated array parameters
	let mut qs = QueryParameters::new();
	for filter in filters {
		match filter {
			FilterValue::Sort { index, .. } => {
				if let Some(id) = SORT_IDS.get(index as usize) {
					sort = (*id).to_string();
				}
			}
			FilterValue::Select { id, value } => match id.as_str() {
				"ctgcon" => ctgcon = value,
				"tagcon" => tagcon = value,
				"totalchapter" => totalchapter = value,
				"ratcon" => ratcon = value,
				"rating" => rating = value,
				"status" => status = value,
				_ => {}
			},
			FilterValue::MultiSelect {
				id,
				included,
				excluded,
			} => {
				for value in &included {
					qs.push(&format!("{id}[]"), Some(value));
				}
				for value in &excluded {
					qs.push(&format!("{id}_excluded[]"), Some(value));
				}
			}
			_ => {}
		}
	}

	qs.push("ctgcon", Some(&ctgcon));
	qs.push("tagcon", Some(&tagcon));
	qs.push("totalchapter", Some(&totalchapter));
	qs.push("ratcon", Some(&ratcon));
	qs.push("rating", Some(&rating));
	qs.push("status", Some(&status));
	qs.push("sort", Some(&sort));
	qs.push("page", Some(&page.to_string()));
	format!("{BASE_URL}/search-adv?{qs}")
}

/// Fetches every tag the site knows about. Passing no search term returns the
/// full list, which the site's own autocomplete pages through.
pub fn fetch_tags() -> Result<Vec<Tag>> {
	let mut response = Request::get(format!("{BASE_URL}/ajax/getTags"))?.send()?;
	Ok(response.get_json::<TagsResponse>()?.data)
}

pub fn build_search_url(query: &str, page: i32) -> String {
	let mut qs = QueryParameters::new();
	qs.push("keyword", Some(query));
	qs.push("type", Some("title"));
	qs.push("page", Some(&page.to_string()));
	format!("{BASE_URL}/search?{qs}")
}

pub fn parse_novel_and_chapter(url: &str) -> Option<(String, Option<String>)> {
	let path = url
		.rsplit("novelfire.net")
		.next()
		.unwrap_or(url)
		.split(['?', '#'])
		.next()
		.unwrap_or("")
		.trim_start_matches('/')
		.trim_end_matches('/');
	let mut parts = path.split('/');
	if parts.next()? != "book" {
		return None;
	}
	let slug = parts.next()?.to_string();
	if slug.is_empty() {
		return None;
	}
	let chapter_key = parts
		.next()
		.filter(|seg| !seg.is_empty() && *seg != "chapters")
		.map(|s| s.to_string());
	Some((slug, chapter_key))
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
	let a = item.select_first("a")?;
	let href = a.attr("abs:href")?;
	let (key, _) = parse_novel_and_chapter(&href)?;
	// listing pages carry the title as an attribute, advanced search results
	// only have the heading
	let title = a.attr("title").or_else(|| {
		item.select_first("h4.novel-title")
			.and_then(|el| el.text())
			.map(|text| text.trim().into())
	})?;
	let cover = item
		.select_first("img")
		.and_then(|img| img.attr("abs:data-src").or_else(|| img.attr("abs:src")));
	Some(Manga {
		key,
		title,
		cover,
		url: Some(href),
		..Default::default()
	})
}

pub fn parse_list_results(html: &Document) -> (Vec<Manga>, bool) {
	let Some(items) = html.select("ul.novel-list li") else {
		return (Vec::new(), false);
	};
	let entries = items
		.into_iter()
		.filter_map(|item| parse_list_item(&item))
		.collect();
	// every paginated page on the site links the next one
	let has_next_page = html.select_first("a[rel=next]").is_some();
	(entries, has_next_page)
}

fn parse_status(info: &Element) -> MangaStatus {
	let Some(spans) = info.select(".header-stats span") else {
		return MangaStatus::Unknown;
	};
	for span in spans {
		let is_status_row = span
			.select_first("small")
			.and_then(|el| el.text())
			.is_some_and(|t| t.trim() == "Status");
		if is_status_row {
			let value = span
				.select_first("strong")
				.and_then(|el| el.text())
				.unwrap_or_default();
			return match value.trim() {
				"Ongoing" => MangaStatus::Ongoing,
				"Completed" => MangaStatus::Completed,
				_ => MangaStatus::Unknown,
			};
		}
	}
	MangaStatus::Unknown
}

pub fn fill_manga_details(html: &Document, mut manga: Manga) -> Result<Manga> {
	let Some(info) = html.select_first("div.novel-info") else {
		bail!("novel info not found");
	};
	let Some(title) = info.select_first(".novel-title").and_then(|el| el.text()) else {
		bail!("title not found");
	};
	manga.title = title;

	manga.authors = info.select("div.author a span").map(|authors| {
		authors
			.filter_map(|el| el.text())
			.map(|t| t.trim().to_string())
			.collect::<Vec<_>>()
	});

	manga.tags = info.select("div.categories ul li").map(|tags| {
		tags.filter_map(|el| el.text())
			.map(|t| t.trim().to_string())
			.collect::<Vec<_>>()
	});
	manga.content_rating = manga
		.tags
		.as_deref()
		.map(content_rating_from_tags)
		.unwrap_or(ContentRating::Unknown);

	manga.status = parse_status(&info);

	manga.description = html
		.select_first("#info div.summary div.content")
		.and_then(|el| el.text())
		.map(|text| text.trim().replace("Show More", "").trim().to_string())
		.map(|desc| match html.select("#info .tags ul li") {
			Some(tags) => {
				let tag_text = tags
					.filter_map(|el| el.text())
					.map(|t| t.trim().to_string())
					.collect::<Vec<_>>()
					.join(", ");
				if tag_text.is_empty() {
					desc
				} else {
					format!("{desc}\n\nTags: {tag_text}")
				}
			}
			None => desc,
		});

	manga.cover = html
		.select_first("div.fixed-img .cover img")
		.and_then(|img| img.attr("abs:src").or_else(|| img.attr("abs:data-src")));

	manga.url = Some(build_novel_url(&manga.key));

	Ok(manga)
}

fn chapter_from_item(item: &Element) -> Option<Chapter> {
	let a = item.select_first("a")?;
	let href = a.attr("abs:href")?;
	let (_, chapter_key) = parse_novel_and_chapter(&href)?;
	let chapter_key = chapter_key?;
	let chapter_number = a
		.select_first(".chapter-no")
		.and_then(|el| el.text())
		.and_then(|t| t.trim().parse::<f32>().ok());
	let mut title = a
		.select_first(".chapter-title")
		.and_then(|el| el.text())
		.map(|t| t.trim().to_string())
		.unwrap_or_default();
	if let Some(n) = chapter_number {
		title = match title.strip_prefix(&format!("Chapter {n}")) {
			Some(rest) => rest
				.trim()
				.strip_prefix(':')
				.or_else(|| rest.trim().strip_prefix('-'))
				.map_or_else(|| rest.trim().to_string(), |t| t.trim().to_string()),
			None => title,
		};
	}
	let title = (!title.is_empty()).then_some(title);
	let date_uploaded = a
		.select_first(".chapter-update")
		.and_then(|el| el.attr("datetime"))
		.and_then(|dt| parse_date(dt, "yyyy-MM-dd HH:mm:ss"));
	Some(Chapter {
		key: chapter_key,
		title,
		chapter_number,
		date_uploaded,
		url: Some(href),
		..Default::default()
	})
}

fn extract_chapters(html: &Document) -> Vec<Chapter> {
	html.select("ul.chapter-list li")
		.into_iter()
		.flatten()
		.filter_map(|item| chapter_from_item(&item))
		.collect()
}

fn last_page_number(html: &Document) -> i32 {
	html.select("ul.pagination li")
		.into_iter()
		.flatten()
		.filter_map(|li| li.text().and_then(|t| t.trim().parse::<i32>().ok()))
		.max()
		.unwrap_or(1)
}

pub fn fetch_all_chapters(first_page: &Document, manga_key: &str) -> Result<Vec<Chapter>> {
	let last_page = last_page_number(first_page);
	let mut chapters = extract_chapters(first_page);
	if last_page > 1 {
		for page in 2..=last_page {
			let url = format!("{}&page={page}", build_chapter_list_url(manga_key));
			let html = request_html(&url)?;
			chapters.extend(extract_chapters(&html));
		}
	}
	Ok(chapters)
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

pub fn extract_chapter_text(html: &Document) -> Result<String> {
	let Some(container) = html.select_first("#content") else {
		bail!("chapter content not found");
	};
	if let Some(divs) = container.select("div") {
		divs.for_each(Element::remove);
	}
	let mut text = String::new();
	convert_element_to_markdown(&container, &mut text);
	let text = text.replace("****", "");
	if text.trim().is_empty() {
		bail!("chapter text not found");
	}
	Ok(text)
}
