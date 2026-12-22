#![no_std]
use aidoku::{
	Chapter, DeepLinkHandler, DeepLinkResult, FilterValue, Listing, ListingProvider, Manga,
	MangaPageResult, Page, PageContent, Result, Source,
	alloc::{String, Vec, vec},
	imports::std::send_partial_result,
	prelude::*,
};

mod helpers;

use helpers::{
	DeepLinkTarget, build_listing_url, build_novel_url, build_search_url, extract_chapter_text,
	fetch_chapter_rendered, fetch_chapters, fill_manga_details, parse_deep_link_target,
	parse_list_results, request_html, resolve_chapter_manga_key,
};

pub const BASE_URL: &str = "https://lightnovelworld.net";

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
		let url = build_search_url(query.as_deref(), filters, page);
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
		if needs_details || needs_chapters {
			let url = build_novel_url(&manga.key);
			let html = request_html(&url)?;
			if needs_details {
				manga = fill_manga_details(&html, manga)?;
				if needs_chapters {
					send_partial_result(&manga);
				}
			}
			if needs_chapters {
				manga.chapters = Some(fetch_chapters(&html));
			}
		}

		Ok(manga)
	}

	fn get_page_list(&self, _manga: Manga, chapter: Chapter) -> Result<Vec<Page>> {
		let rendered = fetch_chapter_rendered(&chapter.key)?;
		let text = extract_chapter_text(&rendered)?;
		Ok(vec![Page {
			content: PageContent::text(text),
			..Default::default()
		}])
	}
}

impl ListingProvider for NovelFire {
	fn get_manga_list(&self, listing: Listing, page: i32) -> Result<MangaPageResult> {
		let url = build_listing_url(listing.id.as_str(), page);
		let html = request_html(&url)?;
		let (entries, has_next_page) = parse_list_results(&html);
		Ok(MangaPageResult {
			entries,
			has_next_page,
		})
	}
}

impl DeepLinkHandler for NovelFire {
	fn handle_deep_link(&self, url: String) -> Result<Option<DeepLinkResult>> {
		let Some(target) = parse_deep_link_target(&url) else {
			return Ok(None);
		};
		match target {
			DeepLinkTarget::Manga(key) => Ok(Some(DeepLinkResult::Manga { key })),
			DeepLinkTarget::Chapter {
				manga_key: Some(manga_key),
				chapter_key,
			} => Ok(Some(DeepLinkResult::Chapter {
				manga_key,
				key: chapter_key,
			})),
			DeepLinkTarget::Chapter {
				manga_key: None,
				chapter_key,
			} => {
				let Some(manga_key) = resolve_chapter_manga_key(&chapter_key)? else {
					return Ok(None);
				};
				Ok(Some(DeepLinkResult::Chapter {
					manga_key,
					key: chapter_key,
				}))
			}
		}
	}
}

register_source!(NovelFire, ListingProvider, DeepLinkHandler);

#[cfg(test)]
mod tests {
	use super::*;
	use aidoku::FilterValue;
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
		let filters = vec![FilterValue::MultiSelect {
			id: "categories".into(),
			included: vec!["yaoi".into()],
			excluded: Vec::new(),
		}];
		let result = source
			.get_search_manga_list(None, 1, filters)
			.expect("filtered search failed");
		assert!(!result.entries.is_empty(), "expected filtered results");

		let unfiltered = source
			.get_search_manga_list(None, 1, Vec::new())
			.expect("unfiltered search failed");
		assert_ne!(
			result.entries[0].key, unfiltered.entries[0].key,
			"genre filter doesn't appear to have been applied"
		);
	}

	#[aidoku_test]
	fn advanced_search_filters_by_type_and_status() {
		let source = NovelFire;
		let filters = vec![
			FilterValue::Select {
				id: "status".into(),
				value: "completed".into(),
			},
			FilterValue::MultiSelect {
				id: "types".into(),
				included: vec!["web-novel-jp".into()],
				excluded: Vec::new(),
			},
		];
		let result = source
			.get_search_manga_list(None, 1, filters)
			.expect("filtered search failed");
		assert!(!result.entries.is_empty(), "expected filtered results");
		assert!(
			result.entries.iter().any(|m| m.key == "evil-god-average"),
			"expected a known completed Japanese web novel"
		);
	}

	#[aidoku_test]
	fn advanced_search_sorts_by_filter() {
		let source = NovelFire;
		let filters = vec![FilterValue::Sort {
			id: "sort".into(),
			index: 5,
			ascending: false,
		}];
		let sorted = source
			.get_search_manga_list(None, 1, filters)
			.expect("sorted search failed");
		let default = source
			.get_search_manga_list(None, 1, Vec::new())
			.expect("unfiltered search failed");
		assert!(!sorted.entries.is_empty(), "expected sorted results");
		assert_ne!(
			sorted.entries[0].key, default.entries[0].key,
			"sort filter doesn't appear to have been applied"
		);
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
	fn series_detail_has_all_chapters() {
		let source = NovelFire;
		let manga = Manga {
			key: "shadow-slave".into(),
			..Default::default()
		};
		let manga = source
			.get_manga_update(manga, true, true)
			.expect("get_manga_update failed");
		assert!(manga.title.to_ascii_lowercase().contains("shadow slave"));
		let authors = manga.authors.as_deref().unwrap_or_default();
		assert_eq!(authors.len(), 1);
		assert_eq!(authors[0], "Guiltythree");
		assert_eq!(manga.status, aidoku::MangaStatus::Ongoing);
		assert!(
			manga
				.tags
				.as_ref()
				.is_some_and(|tags| tags.iter().any(|tag| tag == "Fantasy")),
			"expected genres to be parsed"
		);
		assert!(
			manga
				.description
				.as_deref()
				.is_some_and(|text| text.contains("Growing up in poverty")),
			"expected synopsis to be parsed"
		);
		assert!(
			manga
				.cover
				.as_deref()
				.is_some_and(|cover| cover.starts_with("https://")),
			"expected cover to be parsed"
		);
		assert_eq!(
			manga.url.as_deref(),
			Some("https://lightnovelworld.net/novel/shadow-slave/")
		);
		let chapters = manga.chapters.expect("no chapters returned");
		assert!(
			chapters.len() >= 3276,
			"expected the full chapter list, got {}",
			chapters.len()
		);
		assert_eq!(chapters[0].key, "shadow-slave-chapter-3276");
		assert_eq!(
			chapters[0].title.as_deref(),
			Some("The empire strikes back")
		);
		assert_eq!(chapters[0].chapter_number, Some(3276.0));
		assert_eq!(
			chapters.last().map(|chapter| chapter.key.as_str()),
			Some("shadow-slave-chapter-1")
		);
		let first_number = chapters
			.first()
			.and_then(|chapter| chapter.chapter_number)
			.unwrap_or_default();
		let last_number = chapters
			.last()
			.and_then(|chapter| chapter.chapter_number)
			.unwrap_or_default();
		assert!(
			first_number > last_number,
			"expected newest chapters first, got {first_number} before {last_number}"
		);
		assert!(
			chapters[0].date_uploaded.is_some(),
			"expected chapter date to be parsed"
		);
	}

	#[aidoku_test]
	fn chapter_titles_remove_generated_prefix_and_words_marker() {
		let source = NovelFire;
		let manga = Manga {
			key: "the-extras-progression".into(),
			..Default::default()
		};
		let manga = source
			.get_manga_update(manga, false, true)
			.expect("get_manga_update failed");
		let chapters = manga.chapters.expect("no chapters returned");
		assert_eq!(chapters.len(), 73);
		assert_eq!(chapters[0].title.as_deref(), Some("Seralyn’s Hetrodox [1]"));
		assert_eq!(
			chapters.last().and_then(|chapter| chapter.title.as_deref()),
			Some("Prologue: Third-Wheel")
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
			key: "shadow-slave-chapter-1".into(),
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
	fn newer_chapter_skips_words_marker() {
		let source = NovelFire;
		let manga = Manga {
			key: "shadow-slave".into(),
			..Default::default()
		};
		let chapter = Chapter {
			key: "shadow-slave-chapter-3276".into(),
			..Default::default()
		};
		let pages = source
			.get_page_list(manga, chapter)
			.expect("get_page_list failed");
		assert_eq!(pages.len(), 1);
		match &pages[0].content {
			PageContent::Text(text) => {
				assert!(text.len() > 500, "expected chapter text to be substantial");
				assert!(!text.contains("[ … words ]"));
				assert!(!text.contains("[ ... words ]"));
			}
			_ => panic!("expected PageContent::Text"),
		}
	}

	#[aidoku_test]
	fn deep_link_resolves_series() {
		let source = NovelFire;
		let result = source
			.handle_deep_link("https://lightnovelworld.net/novel/shadow-slave/".into())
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
			.handle_deep_link("https://lightnovelworld.net/shadow-slave-chapter-1/".into())
			.expect("deep link failed")
			.expect("expected Some(DeepLinkResult)");
		match result {
			DeepLinkResult::Chapter { manga_key, key } => {
				assert_eq!(manga_key, "shadow-slave");
				assert_eq!(key, "shadow-slave-chapter-1");
			}
			_ => panic!("expected Chapter deep link"),
		}
	}

	#[aidoku_test]
	fn deep_link_resolves_chapter_with_different_prefix() {
		let source = NovelFire;
		let result = source
			.handle_deep_link(
				"https://lightnovelworld.net/barbarian-s-adventure-in-a-fantasy-world-chapter-50/"
					.into(),
			)
			.expect("deep link failed")
			.expect("expected Some(DeepLinkResult)");
		match result {
			DeepLinkResult::Chapter { manga_key, key } => {
				assert_eq!(manga_key, "barbarians-adventure-in-a-fantasy-world");
				assert_eq!(key, "barbarian-s-adventure-in-a-fantasy-world-chapter-50");
			}
			_ => panic!("expected Chapter deep link"),
		}
	}
}
