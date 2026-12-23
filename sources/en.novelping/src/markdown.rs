use crate::BASE_URL;
use aidoku::{
	alloc::{String, format, string::ToString},
	imports::html::{Element, Html, Kind},
};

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
/// Aidoku renders text pages as markdown.
pub fn html_to_markdown(html: &str) -> Option<String> {
	let document = Html::parse_with_url(html, BASE_URL).ok()?;
	let body = document.select_first("body")?;
	let mut writer = MarkdownWriter::new();
	write_children(&body, &mut writer);
	let text = clean_markdown(&writer.output);
	(!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
	use super::html_to_markdown;
	use aidoku_test::aidoku_test;

	#[aidoku_test]
	fn converts_html_to_markdown() {
		let html = "<p>Hello <strong>bold</strong> and <em>italic</em>.<br>Next line.</p>";
		assert_eq!(
			html_to_markdown(html).as_deref(),
			Some("Hello **bold** and *italic*.  \nNext line.")
		);

		let html = "<style>.hidden{}</style><script>alert('bad')</script><p>One</p><p>Two &amp; <a href=\"https://example.com/page\">link</a>.</p>";
		assert_eq!(
			html_to_markdown(html).as_deref(),
			Some("One\n\nTwo & [link](https://example.com/page).")
		);
		assert_eq!(html_to_markdown(" <p>&nbsp;</p> "), None);
	}
}
