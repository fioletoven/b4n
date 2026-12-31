use b4n_config::keys::KeyCommand;
use b4n_config::themes::SelectColors;
use b4n_tui::utils::{self, center_horizontal, get_proportional_width};
use b4n_tui::widgets::{ErrorHighlightMode, Select};
use b4n_tui::{MouseEventKind, ResponseEvent, Responsive, TuiEvent, table::Table};
use crossterm::event::KeyModifiers;
use ratatui::layout::Rect;
use std::borrow::Cow;

use crate::core::{SharedAppData, SharedAppDataExt, SharedBgWorker};
use crate::ui::widgets::{PatternItem, PatternsList};

/// Defines the varying behaviour between different pickers.
pub trait PickerBehaviour {
    /// Gets prompt shown in the input.
    fn prompt(&self) -> Cow<'_, str>;

    /// Gets colors to use in the picker.
    fn colors(&self) -> SelectColors;

    /// Gets optional accent characters for the input.
    fn accent_characters(&self) -> Option<&str> {
        None
    }

    /// Sets delimiter characters for filter prefix exclusion.
    fn filter_delimiters(&self) -> Vec<char> {
        Vec::new()
    }

    /// Gets flag indicating if select items should be only highlighted on exact filter match.
    fn highlight_exact(&self) -> bool {
        false
    }

    /// Gets the key command used for `reset` action.
    fn reset_key_command(&self) -> KeyCommand;

    /// Gets response event when back/cancel is triggered.
    fn cancel_response(&self) -> ResponseEvent;

    /// Adds an item to the configuration history.
    fn add_item(&self, item: &str);

    /// Removes an item from the configuration history.
    fn remove_item(&self, item: &str) -> bool;

    /// Assigns a key for an item in the configuration history.
    fn assign_key(&self, _item: &str, _key: Option<char>) -> bool {
        false
    }

    /// Gets value indicating whether highlighted item can be removed.
    fn can_remove(&self, item: Option<&PatternItem>) -> bool {
        item.is_some()
    }

    /// Gets error highlight mode for the picker input.
    fn error_mode(&self) -> ErrorHighlightMode {
        ErrorHighlightMode::PromptAndIndex
    }

    /// Validates the current input value.\
    /// Returns `Some(index)` for error position, `None` if valid.
    fn validate(&mut self, _value: &str) -> Option<usize> {
        None
    }

    /// Gets cancel behaviour. Value indicates whether pressing back/escape should restore the previous value.
    /// If false, the current value is kept.
    fn restores_on_cancel(&self) -> bool {
        false
    }

    /// Gets value indicating whether the dialog should block confirm when validation fails.
    fn blocks_on_error(&self) -> bool {
        false
    }

    /// Gets response that should be returned by the picker on accepting selected item.
    fn navigate_into(&mut self, _prefix: &str, _value: &str, _highlighted: Option<&str>) -> ResponseEvent {
        ResponseEvent::Handled
    }

    /// Executes code when the picker is about to show.
    fn on_show(&mut self, _patterns: &mut Select<PatternsList>) -> bool {
        true
    }

    /// Executes code when the picker is about to reset filter, code should return `true` if reset was handled.
    fn on_reset(&mut self, patterns: &mut Select<PatternsList>) -> bool {
        patterns.reset();
        true
    }

    /// Executes code when the picker is about to close, code should return `true` if picker can be closed.
    fn on_close(&mut self, _patterns: &mut Select<PatternsList>, _is_cancel: bool) -> bool {
        true
    }

    /// Called before drawing.
    fn on_draw(&mut self, _patterns: &mut Select<PatternsList>, _area: Rect) {}

    /// Gets value indicating whether header should be visible.
    fn has_header(&self) -> bool {
        true
    }

    /// Draws the header area.
    fn draw_header(&mut self, _frame: &mut ratatui::Frame<'_>, _area: Rect, _colors: &SelectColors) {}

    /// Additional events processing logic that is executed before filter input events.
    fn pre_process_event(
        &mut self,
        _event: &TuiEvent,
        _patterns: &mut Select<PatternsList>,
        _app_data: &SharedAppData,
    ) -> ResponseEvent {
        ResponseEvent::NotHandled
    }

    /// Additional events processing logic that is executed after filter input events.
    fn post_process_event(
        &mut self,
        _event: &TuiEvent,
        _patterns: &mut Select<PatternsList>,
        _app_data: &SharedAppData,
    ) -> ResponseEvent {
        ResponseEvent::NotHandled
    }
}

pub struct Picker<B: PickerBehaviour> {
    pub is_visible: bool,
    app_data: SharedAppData,
    worker: Option<SharedBgWorker>,
    patterns: Select<PatternsList>,
    current: String,
    highlight_on_complete: bool,
    width: u16,
    behaviour: B,
}

impl<B: PickerBehaviour> Picker<B> {
    /// Creates new [`Picker`] instance.
    pub fn new_picker(app_data: SharedAppData, worker: Option<SharedBgWorker>, width: u16, behaviour: B) -> Self {
        let caption = format!(" {} ", app_data.borrow().config.symbols.accept.raw);
        let mut select = Select::new(PatternsList::default(), behaviour.colors(), false, true)
            .with_prompt(behaviour.prompt())
            .with_required(true)
            .with_highlight_exact(behaviour.highlight_exact())
            .with_filter_delimiters(behaviour.filter_delimiters())
            .with_accept_button(caption, true)
            .with_clipboard(app_data.borrow().get_clipboard());

        if let Some(accents) = behaviour.accent_characters() {
            select = select.with_accent_characters(accents);
        }

        select.set_error_mode(behaviour.error_mode());

        Self {
            is_visible: false,
            app_data,
            worker,
            patterns: select,
            current: String::new(),
            highlight_on_complete: false,
            width,
            behaviour,
        }
    }

    /// Sets flag indicating that item should be highlighted on complete key press.
    pub fn with_highlight_on_complete(mut self, highlight_on_complete: bool) -> Self {
        self.highlight_on_complete = highlight_on_complete;
        self
    }

    /// Marks the picker as visible and loads items.
    pub fn show(&mut self) {
        if self.behaviour.on_show(&mut self.patterns) {
            if self.current != self.patterns.value() {
                self.set_value(self.patterns.value().into());
            }

            self.patterns.update_items_filter();
            self.patterns.set_colors(self.behaviour.colors());
            self.patterns.set_prompt(self.behaviour.prompt());
            self.patterns.show_accept_button(self.app_data.borrow().is_mouse_enabled);
            self.patterns.highlight_accept_button(false);
            self.is_visible = true;
        }
    }

    /// Copies `self` value into a new `Option`.
    pub fn to_option(&self) -> Option<String> {
        let value = self.patterns.value_full();
        if value.is_empty() { None } else { Some(value.to_owned()) }
    }

    /// Returns the current input value.
    pub fn value(&self) -> &str {
        self.patterns.value_full()
    }

    /// Sets the input value.
    pub fn set_value(&mut self, value: String) {
        self.patterns.set_value(value.clone());
        self.current = value;
        self.run_validation();
    }

    /// Resets the input value to empty.
    pub fn reset(&mut self) {
        self.patterns.reset();
        self.current = String::new();
    }

    /// Returns picker behaviour.
    pub fn behaviour(&self) -> &B {
        &self.behaviour
    }

    /// Returns mutable picker behaviour.
    pub fn behaviour_mut(&mut self) -> &mut B {
        &mut self.behaviour
    }

    /// Sets flag indicating if empty value is allowed.
    pub fn allow_empty(&mut self, allow_empty: bool) {
        self.patterns.allow_no_selection(allow_empty);
        self.patterns.set_required(!allow_empty);
    }

    /// Draws the picker on the provided frame area.
    pub fn draw(&mut self, frame: &mut ratatui::Frame<'_>, area: Rect) {
        if !self.is_visible {
            return;
        }

        let width = get_proportional_width(area.width, self.width, true);
        let area = center_horizontal(area, width, self.patterns.get_screen_height());

        self.behaviour.on_draw(&mut self.patterns, area);
        self.patterns.set_prompt(self.behaviour.prompt());

        let colors = self.patterns.colors();
        utils::clear_area(frame, area, colors.items.normal.bg);
        if area.top() > 0 && self.behaviour.has_header() {
            let header_area = Rect::new(area.x, area.y.saturating_sub(1), area.width, 1);
            self.behaviour.draw_header(frame, header_area, colors);
        }

        self.patterns.draw(frame, area, &self.app_data.borrow().config.symbols);
    }

    /// Highlights picker item by name.
    pub fn highlight_item(&mut self, name: &str) {
        self.patterns.items.list.highlight_item_by_name(name);
    }

    fn run_validation(&mut self) {
        let error_pos = self.behaviour.validate(self.patterns.value_full());
        self.patterns.set_error(error_pos);
    }

    fn remember_pattern(&mut self) {
        let pattern = self.patterns.value_full();
        self.current = pattern.to_owned();
        self.behaviour.add_item(pattern);
        self.save_history_file();
    }

    fn save_history_file(&mut self) {
        if let Some(worker) = &self.worker {
            worker.borrow_mut().save_history(self.app_data.borrow().history.clone());
        }
    }

    fn assign_key(&mut self, key: Option<char>) {
        if let Some(item) = self.patterns.items.get_highlighted()
            && !item.is_fixed()
            && self.behaviour.assign_key(item.value(), key)
        {
            self.patterns.items.assign_key(key);
            self.save_history_file();
        }
    }

    fn complete_with_selected_item(&mut self) {
        if let Some(pattern) = self.patterns.items.get_highlighted_item_name().map(String::from) {
            self.patterns.set_value(pattern);
            self.run_validation();
        }
    }

    fn process_enter_key(&mut self) -> ResponseEvent {
        if !self.behaviour.on_close(&mut self.patterns, false) || (self.behaviour.blocks_on_error() && self.patterns.has_error())
        {
            return ResponseEvent::Handled;
        }

        self.remember_pattern();
        self.is_visible = false;

        self.behaviour.navigate_into(
            self.patterns.value_prefix(),
            self.patterns.value(),
            self.patterns.get_highlighted_item_name(),
        )
    }
}

impl<B: PickerBehaviour> Responsive for Picker<B> {
    fn process_event(&mut self, event: &TuiEvent) -> ResponseEvent {
        if !self.is_visible {
            return ResponseEvent::NotHandled;
        }

        if self.app_data.has_binding(event, self.behaviour.reset_key_command())
            && !self.patterns.value_full().is_empty()
            && self.behaviour.on_reset(&mut self.patterns)
        {
            return ResponseEvent::Handled;
        }

        if self.app_data.has_binding(event, KeyCommand::NavigateDelete) {
            if self.behaviour.can_remove(self.patterns.items.get_highlighted())
                && let Some(removed) = self.patterns.items.remove_highlighted()
                && self.behaviour.remove_item(&removed)
            {
                self.save_history_file();
            }

            return ResponseEvent::Handled;
        }

        if (self.app_data.has_binding(event, KeyCommand::NavigateBack)
            || event.is_out(MouseEventKind::LeftClick, self.patterns.area()))
            && self.behaviour.on_close(&mut self.patterns, true)
        {
            self.is_visible = false;
            if self.behaviour.restores_on_cancel() {
                self.patterns.set_value(self.current.clone());
            }

            return self.behaviour.cancel_response();
        }

        if let Some(line) = event.get_line_no(MouseEventKind::LeftClick, KeyModifiers::NONE, self.patterns.items_area()) {
            self.patterns.items.highlight_item_by_line(line);
            if self.behaviour.on_close(&mut self.patterns, false) {
                self.complete_with_selected_item();
                self.remember_pattern();
                self.is_visible = false;

                return self.behaviour.navigate_into(
                    self.patterns.value_prefix(),
                    self.patterns.value(),
                    self.patterns.get_highlighted_item_name(),
                );
            }

            self.patterns.items.clear();
            return ResponseEvent::Handled;
        }

        if self.app_data.has_binding(event, KeyCommand::NavigateComplete) {
            if self.highlight_on_complete && !self.patterns.is_anything_highlighted() {
                self.patterns.items.highlight_first_item();
            }

            self.complete_with_selected_item();
            return ResponseEvent::Handled;
        }

        if self.app_data.has_binding(event, KeyCommand::NavigateInto) {
            return self.process_enter_key();
        }

        if let Some(key) = key_assignment(event) {
            self.assign_key(key);
            return ResponseEvent::Handled;
        }

        let result = self.behaviour.pre_process_event(event, &mut self.patterns, &self.app_data);
        if result != ResponseEvent::NotHandled {
            return result;
        }

        if self.patterns.process_event(event) == ResponseEvent::Accepted {
            return self.process_enter_key();
        }

        self.run_validation();

        let result = self.behaviour.post_process_event(event, &mut self.patterns, &self.app_data);
        if result != ResponseEvent::NotHandled {
            return result;
        }

        ResponseEvent::Handled
    }
}

fn key_assignment(event: &TuiEvent) -> Option<Option<char>> {
    let TuiEvent::Key(key) = event else { return None };
    if key.modifiers != KeyModifiers::ALT {
        return None;
    }

    match key.code.as_char()? {
        '-' => Some(None),
        c if c.is_ascii_digit() => Some(Some(c)),
        _ => None,
    }
}
