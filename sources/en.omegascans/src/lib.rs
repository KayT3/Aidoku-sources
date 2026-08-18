#![no_std]
use aidoku::{
	Chapter, DeepLinkHandler, DeepLinkResult, FilterValue, Listing, ListingProvider, Manga,
	MangaPageResult, Page, PageContent, Result, Source,
	alloc::{String, Vec, string::ToString},
	helpers::uri::QueryParameters,
	imports::{net::Request, std::send_partial_result},
	prelude::*,
};

mod models;

use models::*;

pub const BASE_URL: &str = "https://omegascans.org";
const API_URL: &str = "https://api.omegascans.org";

const PER_PAGE: i32 = 24;
/// Matches the order of the sort filter options.
const SORT_IDS: &[&str] = &["latest", "total_views", "rating", "title", "created_at"];

struct OmegaScans;

/// Query parameters shared by every listing request.
fn base_query(page: i32) -> QueryParameters {
	let mut qs = QueryParameters::new();
	qs.push("adult", Some("true"));
	qs.push("page", Some(&page.to_string()));
	qs.push("perPage", Some(&PER_PAGE.to_string()));
	qs
}

fn request_list(qs: &QueryParameters) -> Result<MangaPageResult> {
	let mut response = Request::get(format!("{API_URL}/query?{qs}"))?.send()?;
	let result = response.get_json::<Paginated<SeriesEntry>>()?;
	Ok(MangaPageResult {
		entries: result
			.data
			.into_iter()
			.map(SeriesEntry::into_manga)
			.collect(),
		has_next_page: result.meta.current_page < result.meta.last_page,
	})
}

impl Source for OmegaScans {
	fn new() -> Self {
		Self
	}

	fn get_search_manga_list(
		&self,
		query: Option<String>,
		page: i32,
		filters: Vec<FilterValue>,
	) -> Result<MangaPageResult> {
		let mut qs = base_query(page);
		qs.push("query_string", Some(query.unwrap_or_default().trim()));

		// the api returns nothing when orderBy is missing a value, so it's
		// always set, defaulting to the sort filter default
		let mut order_by = SORT_IDS[0];
		let mut order = "desc";
		for filter in filters {
			match filter {
				FilterValue::Sort {
					index, ascending, ..
				} => {
					order_by = SORT_IDS.get(index as usize).copied().unwrap_or(SORT_IDS[0]);
					order = if ascending { "asc" } else { "desc" };
				}
				FilterValue::Select { id, value } if !value.is_empty() => {
					qs.push(&id, Some(&value))
				}
				FilterValue::MultiSelect { id, included, .. } if !included.is_empty() => {
					qs.push(&id, Some(&format!("[{}]", included.join(","))))
				}
				_ => {}
			}
		}
		qs.push("orderBy", Some(order_by));
		qs.push("order", Some(order));

		request_list(&qs)
	}

	fn get_manga_update(
		&self,
		mut manga: Manga,
		needs_details: bool,
		needs_chapters: bool,
	) -> Result<Manga> {
		// the chapter list is keyed by series id, which only the details
		// endpoint provides, so it's always fetched
		let mut response = Request::get(format!("{API_URL}/series/{}", manga.key))?.send()?;
		let details = response.get_json::<SeriesDetails>()?;
		let series_id = details.id;

		if needs_details {
			details.fill(&mut manga);
			if needs_chapters {
				send_partial_result(&manga);
			}
		}

		if needs_chapters {
			// ponytail: the longest series has 270 chapters, so one page holds
			// them all. Paginate with meta.last_page if that ever changes.
			let mut qs = QueryParameters::new();
			qs.push("page", Some("1"));
			qs.push("perPage", Some("1000"));
			qs.push("series_id", Some(&series_id.to_string()));

			let mut response = Request::get(format!("{API_URL}/chapter/query?{qs}"))?.send()?;
			let result = response.get_json::<Paginated<ChapterEntry>>()?;
			manga.chapters = Some(
				result
					.data
					.into_iter()
					.map(|chapter| chapter.into_chapter(&manga.key))
					.collect(),
			);
		}

		Ok(manga)
	}

	fn get_page_list(&self, manga: Manga, chapter: Chapter) -> Result<Vec<Page>> {
		let url = format!("{API_URL}/chapter/{}/{}", manga.key, chapter.key);
		let mut response = Request::get(url)?.send()?;
		let result = response.get_json::<ChapterResponse>()?;

		if result.paywall {
			bail!("This chapter requires a paid account on the website");
		}

		if let Some(text) = result.chapter.text() {
			return Ok(Vec::from([Page {
				content: PageContent::text(text),
				..Default::default()
			}]));
		}

		let Some(data) = result.chapter.chapter_data else {
			bail!("Chapter has no content");
		};
		Ok(data
			.images
			.into_iter()
			.map(|url| Page {
				content: PageContent::url(url),
				..Default::default()
			})
			.collect())
	}
}

impl ListingProvider for OmegaScans {
	fn get_manga_list(&self, listing: Listing, page: i32) -> Result<MangaPageResult> {
		let mut qs = base_query(page);
		qs.push("query_string", Some(""));
		match listing.id.as_str() {
			"popular" => qs.push("orderBy", Some("total_views")),
			"novels" => {
				qs.push("series_type", Some("Novel"));
				qs.push("orderBy", Some("latest"));
			}
			_ => qs.push("orderBy", Some("latest")),
		}
		qs.push("order", Some("desc"));
		request_list(&qs)
	}
}

impl DeepLinkHandler for OmegaScans {
	fn handle_deep_link(&self, url: String) -> Result<Option<DeepLinkResult>> {
		let Some(path) = url.strip_prefix(BASE_URL) else {
			return Ok(None);
		};
		let mut parts = path.trim_start_matches('/').split('/');
		if parts.next() != Some("series") {
			return Ok(None);
		}
		let Some(manga_key) = parts.next().filter(|slug| !slug.is_empty()) else {
			return Ok(None);
		};
		Ok(Some(match parts.next().filter(|slug| !slug.is_empty()) {
			Some(chapter_key) => DeepLinkResult::Chapter {
				manga_key: manga_key.into(),
				key: chapter_key.into(),
			},
			None => DeepLinkResult::Manga {
				key: manga_key.into(),
			},
		}))
	}
}

register_source!(OmegaScans, ListingProvider, DeepLinkHandler);

#[cfg(test)]
mod tests {
	use super::*;
	use aidoku_test::aidoku_test;

	#[aidoku_test]
	fn search_returns_results() {
		let result = OmegaScans
			.get_search_manga_list(Some("milf".into()), 1, Vec::new())
			.expect("search failed");
		assert!(
			result
				.entries
				.iter()
				.any(|manga| manga.title.to_ascii_lowercase().contains("milf")),
			"expected a milf result, got {:?}",
			result.entries.iter().map(|m| &m.title).collect::<Vec<_>>()
		);
	}

	#[aidoku_test]
	fn genre_filter_narrows_results() {
		let filters = Vec::from([FilterValue::MultiSelect {
			id: "tags_ids".into(),
			included: Vec::from(["13".into()]), // Isekai
			excluded: Vec::new(),
		}]);
		let result = OmegaScans
			.get_search_manga_list(None, 1, filters)
			.expect("filtered search failed");
		assert!(!result.entries.is_empty(), "expected isekai results");
		assert!(
			result.entries.len() < 24 || !result.has_next_page,
			"filter doesn't appear to have been applied"
		);
	}

	#[aidoku_test]
	fn comic_details_and_chapters() {
		let manga = Manga {
			key: "sex-stopwatch".into(),
			..Default::default()
		};
		let manga = OmegaScans
			.get_manga_update(manga, true, true)
			.expect("get_manga_update failed");
		assert_eq!(manga.title, "Sex Stopwatch");
		assert!(manga.cover.is_some());
		assert!(manga.description.is_some());
		let chapters = manga.chapters.expect("no chapters returned");
		assert_eq!(chapters.len(), 156);
		assert_eq!(chapters[0].chapter_number, Some(155.0));
		assert!(chapters[0].date_uploaded.is_some());
	}

	#[aidoku_test]
	fn comic_pages_are_images() {
		let manga = Manga {
			key: "sex-stopwatch".into(),
			..Default::default()
		};
		let chapter = Chapter {
			key: "chapter-1".into(),
			..Default::default()
		};
		let pages = OmegaScans
			.get_page_list(manga, chapter)
			.expect("get_page_list failed");
		assert!(pages.len() > 1);
		match &pages[0].content {
			PageContent::Url(url, _) => assert!(url.starts_with("https://")),
			_ => panic!("expected an image page"),
		}
	}

	#[aidoku_test]
	fn novel_pages_are_text() {
		let manga = Manga {
			key: "the-scion-of-the-labyrinth-city".into(),
			..Default::default()
		};
		let chapter = Chapter {
			key: "chapter-1".into(),
			..Default::default()
		};
		let pages = OmegaScans
			.get_page_list(manga, chapter)
			.expect("get_page_list failed");
		assert_eq!(pages.len(), 1);
		match &pages[0].content {
			PageContent::Text(text) => {
				assert!(text.len() > 500, "novel text looks truncated");
				assert!(text.contains("\n\n"), "paragraph breaks were lost");
			}
			_ => panic!("expected a text page"),
		}
	}

	#[aidoku_test]
	fn locked_chapters_are_marked() {
		let manga = Manga {
			key: "the-scion-of-the-labyrinth-city".into(),
			..Default::default()
		};
		let manga = OmegaScans
			.get_manga_update(manga, false, true)
			.expect("get_manga_update failed");
		let chapters = manga.chapters.expect("no chapters returned");
		assert!(chapters.iter().any(|chapter| chapter.locked));
		assert!(chapters.iter().any(|chapter| !chapter.locked));
	}

	#[aidoku_test]
	fn deep_links_resolve() {
		let manga = OmegaScans
			.handle_deep_link("https://omegascans.org/series/sex-stopwatch".into())
			.expect("deep link failed");
		assert_eq!(
			manga,
			Some(DeepLinkResult::Manga {
				key: "sex-stopwatch".into()
			})
		);

		let chapter = OmegaScans
			.handle_deep_link("https://omegascans.org/series/sex-stopwatch/chapter-1".into())
			.expect("deep link failed");
		assert_eq!(
			chapter,
			Some(DeepLinkResult::Chapter {
				manga_key: "sex-stopwatch".into(),
				key: "chapter-1".into()
			})
		);
	}
}
