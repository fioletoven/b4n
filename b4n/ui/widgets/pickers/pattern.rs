use b4n_common::truncate;
use b4n_config::HistoryItem;
use b4n_list::{BasicFilterContext, Filterable, Row};
use std::borrow::Cow;

const ICON_WIDTH: usize = 2;
const KEY_WIDTH: usize = 2;

/// Filter pattern item.
#[derive(Default)]
pub struct PatternItem {
    value: String,
    lowercase_value: String,
    sort_value: Option<String>,
    icon: Option<char>,
    key: Option<char>,
    is_fixed: bool,
}

impl PatternItem {
    /// Creates new fixed [`PatternItem`] instance.
    pub fn fixed(value: String) -> Self {
        let lowercase_value = value.to_ascii_lowercase();
        Self {
            value,
            lowercase_value,
            is_fixed: true,
            ..Default::default()
        }
    }

    /// Returns pattern item value.
    pub fn value(&self) -> &str {
        &self.value
    }

    /// Returns `true` if pattern item is fixed.
    pub fn is_fixed(&self) -> bool {
        self.is_fixed
    }

    /// Returns pattern item icon.
    pub fn icon(&self) -> Option<char> {
        self.icon
    }

    /// Sets new icon value.
    pub fn set_icon(&mut self, icon: Option<char>) {
        self.icon = icon;
    }

    /// Returns the shortcut key assigned to this item.
    pub fn key(&self) -> Option<char> {
        self.key
    }

    /// Sets new shortcut key.
    pub fn set_key(&mut self, key: Option<char>) {
        self.key = key;
    }

    /// Sets sort value.
    pub fn set_sort_value(&mut self, sort_value: Option<String>) {
        self.sort_value = sort_value;
    }

    fn get_text_width(&self, width: usize) -> usize {
        let icon_width = self.icon.map_or(0, |_| ICON_WIDTH);
        let key_width = self.key.map_or(0, |_| KEY_WIDTH);

        width.saturating_sub(icon_width + key_width)
    }

    fn get_value_width(&self) -> usize {
        self.value.chars().filter(|c| *c != '␝').count()
    }

    fn add_suffix(&self, text: &mut String) {
        if let Some(icon) = self.icon {
            text.push(' ');
            text.push(icon);
        }

        if let Some(key) = self.key {
            text.push(' ');
            text.push(key);
        }
    }
}

impl From<&HistoryItem> for PatternItem {
    fn from(item: &HistoryItem) -> Self {
        PatternItem {
            value: item.value.clone(),
            lowercase_value: item.value.to_ascii_lowercase(),
            key: item.key(),
            ..Default::default()
        }
    }
}

impl From<PatternItem> for String {
    fn from(value: PatternItem) -> Self {
        value.value
    }
}

impl Row for PatternItem {
    fn uid(&self) -> &str {
        &self.value
    }

    fn group(&self) -> &'static str {
        "n/a"
    }

    fn name(&self) -> &str {
        &self.value
    }

    fn get_name(&self, width: usize) -> String {
        self.get_name_with_description(width, "")
    }

    fn get_name_with_description(&self, width: usize, description: &str) -> String {
        let text_width = self.get_text_width(width);
        let padding_len = text_width.saturating_sub(self.get_value_width());
        let description = truncate(description, padding_len.saturating_sub(1));

        let mut text = String::with_capacity(width);
        text.push_str(truncate(&self.value, text_width));

        if description.is_empty() {
            text.extend(std::iter::repeat_n(' ', padding_len));
        } else {
            let padding_len = padding_len.saturating_sub(description.chars().count());
            text.extend(std::iter::repeat_n(' ', padding_len));
            text.push('␝');
            text.push_str(description);
            text.push('␝');
        }

        self.add_suffix(&mut text);

        text
    }

    fn column_text(&self, column: usize) -> Cow<'_, str> {
        Cow::Borrowed(match column {
            1 => &self.value,
            _ => "n/a",
        })
    }

    fn column_sort_text(&self, column: usize) -> &str {
        match column {
            1 => match &self.sort_value {
                Some(sort_value) => sort_value,
                None => &self.value,
            },
            _ => "n/a",
        }
    }

    fn contains(&self, pattern: &str) -> bool {
        self.lowercase_value.contains(&pattern.to_ascii_lowercase())
    }

    fn starts_with(&self, pattern: &str) -> bool {
        self.lowercase_value.starts_with(&pattern.to_ascii_lowercase())
    }

    fn is_equal(&self, pattern: &str) -> bool {
        self.lowercase_value == pattern.to_ascii_lowercase()
    }
}

impl Filterable<BasicFilterContext> for PatternItem {
    fn get_context(pattern: &str, _: Option<&str>) -> BasicFilterContext {
        pattern.to_owned().into()
    }

    fn is_matching(&self, context: &mut BasicFilterContext) -> bool {
        self.contains(&context.pattern)
    }
}
