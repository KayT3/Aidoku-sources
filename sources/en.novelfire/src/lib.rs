#![no_std]
use aidoku::{
	Chapter, DeepLinkHandler, DeepLinkResult, DynamicFilters, Filter, FilterKind, FilterValue,
	Listing, ListingProvider, Manga, MangaPageResult, Page, PageContent, Result, Source,
	alloc::{String, Vec, string::ToString, vec},
	imports::std::send_partial_result,
	prelude::*,
};

mod helpers;

use helpers::{
	build_adv_search_url, build_chapter_list_url, build_chapter_url, build_listing_url,
	build_novel_url, build_search_url, extract_chapter_text, fetch_all_chapters, fetch_tags,
	fill_manga_details, parse_list_results, parse_novel_and_chapter, request_html,
};

pub const BASE_URL: &str = "https://novelfire.net";

struct NovelFire;

impl Source for NovelFire {
	fn new() -> Self {
		Self
	}

	fn get_search_manga_list(
		&self,
		query: Option<String>,
		page: i32,
		filters: Vec<FilterValue>,
	) -> Result<MangaPageResult> {
		// the site can search by title or filter, but not both at once
		let url = match query.filter(|query| !query.is_empty()) {
			Some(query) => build_search_url(&query, page),
			None => build_adv_search_url(filters, page),
		};
		let html = request_html(&url)?;
		let (entries, has_next_page) = parse_list_results(&html);
		Ok(MangaPageResult {
			entries,
			has_next_page,
		})
	}

	fn get_manga_update(
		&self,
		mut manga: Manga,
		needs_details: bool,
		needs_chapters: bool,
	) -> Result<Manga> {
		if needs_details {
			let url = build_novel_url(&manga.key);
			let html = request_html(&url)?;
			manga = fill_manga_details(&html, manga)?;
			if needs_chapters {
				send_partial_result(&manga);
			}
		}

		if needs_chapters {
			let url = build_chapter_list_url(&manga.key);
			let html = request_html(&url)?;
			manga.chapters = Some(fetch_all_chapters(&html, &manga.key)?);
		}

		Ok(manga)
	}

	fn get_page_list(&self, manga: Manga, chapter: Chapter) -> Result<Vec<Page>> {
		let url = build_chapter_url(&manga.key, &chapter.key);
		let html = request_html(&url)?;
		let text = extract_chapter_text(&html)?;
		Ok(vec![Page {
			content: PageContent::text(text),
			..Default::default()
		}])
	}
}

impl ListingProvider for NovelFire {
	fn get_manga_list(&self, listing: Listing, page: i32) -> Result<MangaPageResult> {
		let sort = match listing.id.as_str() {
			"latest" => "latest-release",
			_ => "popular",
		};
		let url = build_listing_url(sort, "all", page);
		let html = request_html(&url)?;
		let (entries, has_next_page) = parse_list_results(&html);
		Ok(MangaPageResult {
			entries,
			has_next_page,
		})
	}
}

impl DynamicFilters for NovelFire {
	/// The site has over a thousand tags, served by an autocomplete endpoint
	/// rather than rendered into the search page, so they're fetched live.
	fn get_dynamic_filters(&self) -> Result<Vec<Filter>> {
		let tags = fetch_tags()?;
		let (options, ids) = tags
			.into_iter()
			.map(|tag| (tag.name.into(), tag.id.to_string().into()))
			.unzip();
		Ok(vec![Filter {
			id: "tags".into(),
			title: Some("Tags".into()),
			hide_from_header: None,
			kind: FilterKind::MultiSelect {
				is_genre: false,
				can_exclude: true,
				uses_tag_style: true,
				options,
				ids: Some(ids),
				default_included: None,
				default_excluded: None,
			},
		}])
	}
}

impl DeepLinkHandler for NovelFire {
	fn handle_deep_link(&self, url: String) -> Result<Option<DeepLinkResult>> {
		let Some((slug, chapter_key)) = parse_novel_and_chapter(&url) else {
			return Ok(None);
		};
		if let Some(key) = chapter_key {
			Ok(Some(DeepLinkResult::Chapter {
				manga_key: slug,
				key,
			}))
		} else {
			Ok(Some(DeepLinkResult::Manga { key: slug }))
		}
	}
}

register_source!(NovelFire, ListingProvider, DynamicFilters, DeepLinkHandler);

#[cfg(test)]
mod tests {
	use super::*;
	use aidoku_test::aidoku_test;

	#[aidoku_test]
	fn search_returns_results() {
		let source = NovelFire;
		let result = source
			.get_search_manga_list(Some("shadow slave".into()), 1, Vec::new())
			.expect("search failed");
		assert!(!result.entries.is_empty(), "expected at least one result");
		assert!(
			result
				.entries
				.iter()
				.any(|m| m.title.to_ascii_lowercase().contains("shadow slave")),
			"expected 'Shadow Slave' in results"
		);
	}

	#[aidoku_test]
	fn advanced_search_filters_by_genre() {
		let source = NovelFire;
		// Yaoi, which no unfiltered listing would be full of
		let filters = vec![FilterValue::MultiSelect {
			id: "categories".into(),
			included: vec!["14".into()],
			excluded: Vec::new(),
		}];
		let result = source
			.get_search_manga_list(None, 1, filters)
			.expect("filtered search failed");
		assert!(!result.entries.is_empty(), "expected filtered results");
		assert!(result.has_next_page, "expected more than one page");

		let unfiltered = source
			.get_search_manga_list(None, 1, Vec::new())
			.expect("unfiltered search failed");
		assert_ne!(
			result.entries[0].key, unfiltered.entries[0].key,
			"genre filter doesn't appear to have been applied"
		);
	}

	#[aidoku_test]
	fn advanced_search_filters_by_tag() {
		let source = NovelFire;
		// tag ids come from the dynamic filter, 95 is Cultivation
		let filters = vec![FilterValue::MultiSelect {
			id: "tags".into(),
			included: vec!["95".into()],
			excluded: Vec::new(),
		}];
		let result = source
			.get_search_manga_list(None, 1, filters)
			.expect("tag search failed");
		assert!(!result.entries.is_empty(), "expected tagged results");
	}

	#[aidoku_test]
	fn dynamic_tag_filter_is_populated() {
		let source = NovelFire;
		let filters = source
			.get_dynamic_filters()
			.expect("failed to fetch dynamic filters");
		assert_eq!(filters.len(), 1);
		match &filters[0].kind {
			FilterKind::MultiSelect { options, ids, .. } => {
				let ids = ids.as_ref().expect("tag filter is missing ids");
				assert_eq!(options.len(), ids.len());
				assert!(options.len() > 1000, "expected the full tag list");
				assert!(ids.iter().all(|id| id.parse::<i32>().is_ok()));
			}
			_ => panic!("expected a multi-select filter"),
		}
	}

	#[aidoku_test]
	fn listings_return_distinct_results() {
		let source = NovelFire;
		let listing = |id: &str| {
			source
				.get_manga_list(
					Listing {
						id: id.into(),
						..Default::default()
					},
					1,
				)
				.unwrap_or_else(|_| panic!("{id} listing failed"))
		};
		let popular = listing("popular");
		let latest = listing("latest");
		assert!(!popular.entries.is_empty(), "expected popular results");
		assert!(!latest.entries.is_empty(), "expected latest results");
		assert_ne!(
			popular.entries[0].key, latest.entries[0].key,
			"popular and latest listings look identical"
		);
	}

	#[aidoku_test]
	fn series_detail_has_chapters() {
		let source = NovelFire;
		let manga = Manga {
			key: "shadow-slave".into(),
			..Default::default()
		};
		let manga = source
			.get_manga_update(manga, true, true)
			.expect("get_manga_update failed");
		assert!(manga.title.to_ascii_lowercase().contains("shadow slave"));
		let chapters = manga.chapters.expect("no chapters returned");
		assert!(
			chapters.len() > 100,
			"expected a substantial chapter list, got {}",
			chapters.len()
		);
	}

	#[aidoku_test]
	fn page_list_returns_text_page() {
		let source = NovelFire;
		let manga = Manga {
			key: "shadow-slave".into(),
			..Default::default()
		};
		let chapter = Chapter {
			key: "chapter-1".into(),
			..Default::default()
		};
		let pages = source
			.get_page_list(manga, chapter)
			.expect("get_page_list failed");
		assert_eq!(pages.len(), 1);
		match &pages[0].content {
			PageContent::Text(text) => {
				assert!(!text.is_empty());
				assert!(text.len() > 50, "expected chapter text to be substantial");
			}
			_ => panic!("expected PageContent::Text"),
		}
	}

	#[aidoku_test]
	fn deep_link_resolves_series() {
		let source = NovelFire;
		let result = source
			.handle_deep_link("https://novelfire.net/book/shadow-slave".into())
			.expect("deep link failed")
			.expect("expected Some(DeepLinkResult)");
		match result {
			DeepLinkResult::Manga { key } => assert_eq!(key, "shadow-slave"),
			_ => panic!("expected Manga deep link"),
		}
	}

	#[aidoku_test]
	fn deep_link_resolves_chapter() {
		let source = NovelFire;
		let result = source
			.handle_deep_link("https://novelfire.net/book/shadow-slave/chapter-1".into())
			.expect("deep link failed")
			.expect("expected Some(DeepLinkResult)");
		match result {
			DeepLinkResult::Chapter { manga_key, key } => {
				assert_eq!(manga_key, "shadow-slave");
				assert_eq!(key, "chapter-1");
			}
			_ => panic!("expected Chapter deep link"),
		}
	}
}
