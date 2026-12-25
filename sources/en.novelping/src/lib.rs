#![no_std]
use aidoku::{
	Chapter, DeepLinkHandler, DeepLinkResult, FilterValue, Listing, ListingProvider, Manga,
	MangaPageResult, Page, PageContent, Result, Source,
	alloc::{String, Vec, vec},
	imports::std::send_partial_result,
	prelude::*,
};

mod helpers;
mod markdown;
mod models;

use helpers::{
	DeepLinkTarget, build_listing_url, build_novel_url, build_search_url, fetch_chapter_content,
	fetch_chapters, fill_manga_details, parse_deep_link_target, parse_list_results, request_html,
};

pub const BASE_URL: &str = "https://novelping.com";

struct NovelPing;

impl Source for NovelPing {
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
		if needs_details {
			let url = build_novel_url(&manga.key);
			let html = request_html(&url)?;
			manga = fill_manga_details(&html, manga)?;
			if needs_chapters {
				send_partial_result(&manga);
			}
		}
		if needs_chapters {
			manga.chapters = Some(fetch_chapters(&manga.key)?);
		}
		Ok(manga)
	}

	fn get_page_list(&self, manga: Manga, chapter: Chapter) -> Result<Vec<Page>> {
		let text = fetch_chapter_content(&manga.key, &chapter.key)?;
		Ok(vec![Page {
			content: PageContent::text(text),
			..Default::default()
		}])
	}
}

impl ListingProvider for NovelPing {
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

impl DeepLinkHandler for NovelPing {
	fn handle_deep_link(&self, url: String) -> Result<Option<DeepLinkResult>> {
		let Some(target) = parse_deep_link_target(&url) else {
			return Ok(None);
		};
		match target {
			DeepLinkTarget::Manga(key) => Ok(Some(DeepLinkResult::Manga { key })),
			DeepLinkTarget::Chapter {
				manga_key,
				chapter_key,
			} => Ok(Some(DeepLinkResult::Chapter {
				manga_key,
				key: chapter_key,
			})),
		}
	}
}

register_source!(NovelPing, ListingProvider, DeepLinkHandler);

#[cfg(test)]
mod tests {
	use super::*;
	use aidoku::{FilterValue, MangaStatus, alloc::string::ToString};
	use aidoku_test::aidoku_test;

	#[aidoku_test]
	fn search_returns_results() {
		let source = NovelPing;
		let result = source
			.get_search_manga_list(Some("shadow slave".into()), 1, Vec::new())
			.expect("search failed");
		assert!(!result.entries.is_empty(), "expected search results");
		assert!(
			result
				.entries
				.iter()
				.any(|manga| manga.key == "shadow-slave"
					|| manga.title.eq_ignore_ascii_case("Shadow Slave")),
			"expected Shadow Slave in results"
		);
		assert!(result.has_next_page, "expected more search results");
	}

	#[aidoku_test]
	fn advanced_search_filters_by_author() {
		let source = NovelPing;
		let filters = vec![FilterValue::Text {
			id: "author".into(),
			value: "Guiltythree".into(),
		}];
		let result = source
			.get_search_manga_list(None, 1, filters)
			.expect("author search failed");
		assert!(!result.entries.is_empty(), "expected author results");
		assert!(
			result
				.entries
				.iter()
				.any(|manga| manga.key == "shadow-slave"),
			"expected Shadow Slave from Guiltythree filter"
		);
	}

	#[aidoku_test]
	fn advanced_search_filters_by_status_and_genre() {
		let source = NovelPing;
		let filters = vec![
			FilterValue::Select {
				id: "status".into(),
				value: "completed".into(),
			},
			FilterValue::MultiSelect {
				id: "genres".into(),
				included: vec!["ACTION".into()],
				excluded: Vec::new(),
			},
		];
		let result = source
			.get_search_manga_list(None, 1, filters)
			.expect("filtered search failed");
		assert!(!result.entries.is_empty(), "expected filtered results");
	}

	#[aidoku_test]
	fn advanced_search_sorts_by_filter() {
		let source = NovelPing;
		let default = source
			.get_search_manga_list(Some("shadow slave".into()), 1, Vec::new())
			.expect("default search failed");
		let sorted = source
			.get_search_manga_list(
				Some("shadow slave".into()),
				1,
				vec![FilterValue::Sort {
					id: "sort".into(),
					index: 1,
					ascending: false,
				}],
			)
			.expect("sorted search failed");
		assert!(!sorted.entries.is_empty(), "expected sorted results");
		assert_ne!(
			sorted.entries[0].key, default.entries[0].key,
			"sort filter doesn't appear to have been applied"
		);
	}

	#[aidoku_test]
	fn listings_return_results() {
		let source = NovelPing;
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
		let hot = listing("hot");
		let updates = listing("updates");
		let complete = listing("complete");
		let popular = listing("popular");
		assert!(!hot.entries.is_empty(), "expected trending results");
		assert!(!updates.entries.is_empty(), "expected update results");
		assert!(!complete.entries.is_empty(), "expected completed results");
		assert!(!popular.entries.is_empty(), "expected popular results");
		assert!(popular.has_next_page, "expected more popular pages");
		assert_eq!(popular.entries[0].key, "shadow-slave");
		assert_ne!(
			complete.entries[0].key, popular.entries[0].key,
			"completed and popular listings look identical"
		);
	}

	#[aidoku_test]
	fn series_detail_has_all_chapters() {
		let source = NovelPing;
		let manga = Manga {
			key: "shadow-slave".into(),
			..Default::default()
		};
		let manga = source
			.get_manga_update(manga, true, true)
			.expect("get_manga_update failed");
		assert_eq!(manga.title, "Shadow Slave");
		assert_eq!(manga.authors, Some(vec!["Guiltythree".to_string()]));
		assert_eq!(manga.status, MangaStatus::Ongoing);
		assert!(
			manga
				.cover
				.as_deref()
				.is_some_and(|cover| cover.starts_with("https://")),
			"expected cover to be parsed"
		);
		assert!(
			manga
				.description
				.as_deref()
				.is_some_and(|text| text.contains("Growing up in poverty")),
			"expected description to be parsed"
		);
		assert_eq!(
			manga.url.as_deref(),
			Some("https://novelping.com/book/shadow-slave")
		);
		let tags = manga.tags.as_ref().expect("expected tags");
		assert!(tags.iter().any(|tag| tag == "Action"));
		assert!(tags.iter().any(|tag| tag == "Acting"));
		assert_eq!(
			tags.iter()
				.filter(|tag| tag.eq_ignore_ascii_case("fantasy"))
				.count(),
			1,
			"expected genre/tag duplicates to be removed"
		);

		let chapters = manga.chapters.expect("no chapters returned");
		assert!(
			chapters.len() >= 3200,
			"expected the full chapter list, got {}",
			chapters.len()
		);
		let first = chapters.first().expect("missing first chapter");
		let last = chapters.last().expect("missing last chapter");
		assert_eq!(last.key, "chapter-1-nightmare-begins");
		assert_eq!(last.title.as_deref(), Some("Nightmare Begins"));
		assert_eq!(last.chapter_number, Some(1.0));
		assert!(
			first.chapter_number.unwrap_or_default() > last.chapter_number.unwrap_or_default(),
			"expected newest chapters first"
		);
	}

	#[aidoku_test]
	fn page_list_returns_text_page() {
		let source = NovelPing;
		let manga = Manga {
			key: "shadow-slave".into(),
			..Default::default()
		};
		let chapter = Chapter {
			key: "chapter-1-nightmare-begins".into(),
			..Default::default()
		};
		let pages = source
			.get_page_list(manga, chapter)
			.expect("get_page_list failed");
		assert_eq!(pages.len(), 1);
		match &pages[0].content {
			PageContent::Text(text) => {
				assert!(text.len() > 1000, "expected substantial chapter text");
				assert!(text.contains("Sunny"), "expected chapter content");
				assert!(!text.contains("<p>"), "expected markdown text");
			}
			_ => panic!("expected PageContent::Text"),
		}
	}

	fn raises_watermark(text: &str) -> bool {
		let normalized: String = text
			.chars()
			.filter(|c| {
				!matches!(
					c,
					'\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{2060}' | '\u{feff}'
				)
			})
			.map(|c| match c {
				'о' | 'О' => 'o',
				'е' | 'Е' => 'e',
				'р' | 'Р' => 'p',
				'с' | 'С' => 'c',
				_ => c,
			})
			.collect::<String>()
			.to_ascii_lowercase();
		normalized.contains("novelping")
			|| normalized.contains("novel ping")
			|| [
				"new chapters come out",
				"enjoying the story",
				"read on at",
				"read the latest chapters",
				"this chapter is updated",
				"this chapter was copied",
				"this chapter was taken",
				"the source of this chapter",
				"this story is hosted",
				"visit novelping",
				"you are reading on",
				"get faster updates",
				"follow the newest chapters",
				"find the original chapter",
				"read this novel at",
			]
			.iter()
			.any(|phrase| normalized.contains(phrase))
	}

	#[aidoku_test]
	fn page_list_strips_hidden_watermarks_without_dropping_story() {
		let source = NovelPing;
		let chapters = [
			(
				"chapter-290-judgement-day",
				"Changing Star's words brought the room to dead silence.",
				"A few moments later, they entered the Bright Castle.",
			),
			(
				"chapter-2310-fear-the-truth",
				"I'm going crazy.",
				"He was fairly certain that he had been sucked into the Death Game.",
			),
			(
				"chapter-2859-second-circle",
				"Night was descending on the desert once again.",
				"They had to hurry and conquer Hell.",
			),
			(
				"chapter-3281-marching-legions",
				"The world shook, in peril of being torn apart",
				"Let me show you the strength of the cursed children you have left behind",
			),
		];
		for (key, first, last) in chapters {
			let manga = Manga {
				key: "shadow-slave".into(),
				..Default::default()
			};
			let chapter = Chapter {
				key: key.into(),
				..Default::default()
			};
			let pages = source
				.get_page_list(manga, chapter)
				.unwrap_or_else(|_| panic!("{key}: get_page_list failed"));
			assert_eq!(pages.len(), 1, "{key}: expected one page");
			let PageContent::Text(text) = &pages[0].content else {
				panic!("{key}: expected PageContent::Text");
			};
			assert!(!raises_watermark(text), "{key}: watermark leaked into text");
			assert!(text.contains(first), "{key}: missing opening story text");
			assert!(text.contains(last), "{key}: missing closing story text");
			assert!(
				text.matches("\n\n").count() >= 20,
				"{key}: story paragraphs appear to be missing"
			);
		}
	}

	#[aidoku_test]
	fn deep_links_resolve_series_and_chapter() {
		let source = NovelPing;
		let result = source
			.handle_deep_link("https://novelping.com/book/shadow-slave/".into())
			.expect("deep link failed")
			.expect("expected Some(DeepLinkResult)");
		match result {
			DeepLinkResult::Manga { key } => assert_eq!(key, "shadow-slave"),
			_ => panic!("expected Manga deep link"),
		}

		let result = source
			.handle_deep_link(
				"https://www.novelping.com/book/shadow-slave/chapter-1-nightmare-begins/".into(),
			)
			.expect("deep link failed")
			.expect("expected Some(DeepLinkResult)");
		match result {
			DeepLinkResult::Chapter { manga_key, key } => {
				assert_eq!(manga_key, "shadow-slave");
				assert_eq!(key, "chapter-1-nightmare-begins");
			}
			_ => panic!("expected Chapter deep link"),
		}
	}
}
