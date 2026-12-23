use aidoku::alloc::{String, Vec};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct ChapterListResponse {
	#[serde(default)]
	pub success: bool,
	#[serde(default)]
	pub chapters: Vec<ChapterEntry>,
}

#[derive(Deserialize)]
pub struct ChapterEntry {
	#[serde(default)]
	pub chapter_id: String,
	#[serde(default)]
	pub chapter_name: String,
	#[serde(default)]
	pub url: Option<String>,
	#[serde(default)]
	pub premium: bool,
	#[serde(default)]
	pub platinum: bool,
}

#[derive(Deserialize)]
pub struct ChapterFragmentResponse {
	#[serde(default)]
	pub success: bool,
	#[serde(default)]
	pub redirect: bool,
	#[serde(default)]
	pub chapter: Option<ChapterFragment>,
}

#[derive(Deserialize)]
pub struct ChapterFragment {
	#[serde(default)]
	pub content_html: Option<String>,
	#[serde(default)]
	pub need_buy_chapter: Option<bool>,
}
