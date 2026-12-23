use b4n_config::keys::KeyCommand;
use b4n_config::themes::SelectColors;
use b4n_tui::utils::{center_horizontal, get_proportional_width};
use b4n_tui::widgets::{ActionsList, ErrorHighlightMode, InputValidator, Select, SharedClipboard, ValidatorKind};
use b4n_tui::{MouseEventKind, ResponseEvent, Responsive, TuiEvent, table::Table};
use crossterm::event::KeyModifiers;
use ratatui::layout::{Margin, Position, Rect};
use ratatui::style::{Color, Style};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::core::{AppData, SharedAppData, SharedAppDataExt};

/// Command Palette widget for TUI.
#[derive(Default)]
pub struct CommandPalette {
    pub is_visible: bool,
    app_data: SharedAppData,
    header: Option<String>,
    steps: Vec<Step>,
    index: usize,
    width: u16,
    position: Option<Position>,
    highlight_position: Option<Position>,
    response: Option<Box<dyn FnOnce(Vec<String>) -> ResponseEvent>>,
    is_mouse_menu: bool,
}

impl CommandPalette {
    /// Creates new [`CommandPalette`] instance.
    pub fn new(app_data: SharedAppData, actions: ActionsList, width: u16) -> Self {
        let step = Step::new(&app_data.borrow(), actions);
        Self {
            app_data,
            steps: vec![step],
            width,
            ..Default::default()
        }
    }

    /// Creates new [`CommandPalette`] instance that will be used as mouse menu.
    pub fn menu(app_data: SharedAppData, actions: ActionsList, default_width: u16) -> Self {
        let has_icons = app_data.has_nerd_font();
        let width = actions.get_ui_width(has_icons, default_width);

        let mut step = Step::new(&app_data.borrow(), actions);
        step.select.disable_filter(true);
        step.select.set_colors(app_data.borrow().theme.colors.mouse_menu.clone());
        for item in step.select.items.list.iter_mut() {
            item.data.show_menu_icon(has_icons);
        }

        Self {
            app_data,
            steps: vec![step],
            width,
            is_mouse_menu: true,
            ..Default::default()
        }
    }

    /// Adds header to the command palette.
    pub fn with_header(mut self, text: impl Into<String>) -> Self {
        self.header = Some(text.into());
        self
    }

    /// Adds additional actions step to the command palette.
    pub fn with_step(mut self, mut step: Step) -> Self {
        let colors = self.app_data.borrow().theme.colors.command_palette.clone();
        step.select.set_colors(colors);
        self.steps.push(step);
        self
    }

    /// Sets the initial value for the last added step of the command palette.
    pub fn with_value(mut self, value: impl Into<String>) -> Self {
        let index = self.steps.len().saturating_sub(1);
        self.steps[index].select.set_value(value);
        self.steps[index].validate();
        self
    }

    /// Sets validator for the last added step of the command palette.
    pub fn with_validator(mut self, validator: ValidatorKind) -> Self {
        let index = self.steps.len().saturating_sub(1);
        self.steps[index].validators.push(InputValidator::new(validator));
        self.steps[index].validate();
        self
    }

    /// Sets prompt for the last added step of the command palette.
    pub fn with_prompt(mut self, prompt: &str) -> Self {
        let index = self.steps.len().saturating_sub(1);
        let prompt_end = self.app_data.borrow().config.symbols.prompt.right;
        self.steps[index].select.set_prompt(format!("{prompt}{prompt_end}"));
        self.steps[index].prompt = Some(format!("{prompt}{prompt_end}"));
        self
    }

    /// Highlights one of the actions from the last added step of the command palette.
    pub fn with_highlighted(mut self, name: &str) -> Self {
        let index = self.steps.len().saturating_sub(1);
        self.steps[index].select.highlight(name);
        self
    }

    /// Highlights item under the specified mouse position on the first command palette draw.
    pub fn with_highlighted_position(mut self, position: Option<Position>) -> Self {
        self.highlight_position = position;
        self
    }

    /// Highlights first action from the last added step of the command palette.
    pub fn with_first_highlighted(mut self) -> Self {
        let index = self.steps.len().saturating_sub(1);
        self.steps[index].select.highlight_first();
        self
    }

    /// Sets closure that will be executed to generate [`ResponseEvent`] when all steps will be processed.
    pub fn with_response<F>(mut self, response: F) -> Self
    where
        F: FnOnce(Vec<String>) -> ResponseEvent + 'static,
    {
        self.response = Some(Box::new(response));
        self
    }

    /// Marks [`CommandPalette`] as visible.
    pub fn show(&mut self) {
        self.select_mut().highlight_accept_button(false);
        self.is_visible = true;
        self.position = None;
    }

    /// Marks [`CommandPalette`] as visible and sets position to show and highlight.
    pub fn show_at(&mut self, position: Position) {
        self.select_mut().highlight_accept_button_in(position.x, position.y);
        self.is_visible = true;
        self.highlight_position = Some(position);
        self.position = Some(position);
    }

    /// Marks [`CommandPalette`] as hidden.
    pub fn hide(&mut self) {
        self.is_visible = false;
    }

    /// Returns selected value from the current step.
    pub fn selected(&self) -> &str {
        self.step().select.value()
    }

    /// Draws [`CommandPalette`] on the provided frame area.
    pub fn draw(&mut self, frame: &mut ratatui::Frame<'_>, area: Rect) {
        if !self.is_visible {
            return;
        }

        let area = self.get_area_to_draw(area);

        if let Some(position) = self.highlight_position.take() {
            self.select_mut().highlight_accept_button_in(position.x, position.y);
            if area.contains(position) {
                let line = position
                    .y
                    .saturating_sub(area.y)
                    .saturating_sub(u16::from(self.select().is_filter_visible()));
                self.select_mut().items.highlight_item_by_line(line);
            }
        }

        {
            let colors = if self.is_mouse_menu {
                &self.app_data.borrow().theme.colors.mouse_menu
            } else {
                &self.app_data.borrow().theme.colors.command_palette
            };

            Self::clear_area(frame, area, colors.items.normal.bg);

            if area.top() > 0
                && let Some(header) = self.header.as_deref()
            {
                let area = Rect::new(area.x, area.y.saturating_sub(1), area.width, 1);
                Self::clear_area(frame, area, colors.header.unwrap_or_default().bg);
                self.draw_header(frame, area, header);
            }
        }

        let symbols = self.app_data.borrow().config.symbols.clone();
        self.select_mut().draw(frame, area, &symbols);
    }

    fn get_area_to_draw(&self, area: Rect) -> Rect {
        let width = get_proportional_width(area.width, self.width, !self.is_mouse_menu);
        let height = self.select().get_screen_height();
        if let Some(position) = self.position {
            let x = position.x.min(area.width.saturating_sub(width));
            let y = position.y.min(area.height.saturating_sub(height));
            Rect::new(x, y, width, height.min(area.height))
        } else {
            center_horizontal(area, width, height)
        }
    }

    fn clear_area(frame: &mut ratatui::Frame<'_>, area: Rect, color: Color) {
        let block = Block::new().style(Style::default().bg(color));

        frame.render_widget(Clear, area);
        frame.render_widget(block, area);
    }

    fn draw_header(&self, frame: &mut ratatui::Frame<'_>, area: Rect, text: &str) {
        let colors = if self.is_mouse_menu {
            &self.app_data.borrow().theme.colors.mouse_menu
        } else {
            &self.app_data.borrow().theme.colors.command_palette
        };
        let area = area.inner(Margin::new(1, 0));
        frame.render_widget(Paragraph::new(text).style(&colors.header.unwrap_or_default()), area);
    }

    fn step(&self) -> &Step {
        &self.steps[self.index]
    }

    fn step_mut(&mut self) -> &mut Step {
        &mut self.steps[self.index]
    }

    fn select(&self) -> &Select<ActionsList> {
        &self.steps[self.index].select
    }

    fn select_mut(&mut self) -> &mut Select<ActionsList> {
        &mut self.steps[self.index].select
    }

    fn insert_highlighted_value(&mut self, overwrite_if_not_empty: bool) {
        let Some(uid) = self.select().items.list.get_highlighted_item_uid().map(String::from) else {
            return;
        };

        if self.select().value().is_empty() || overwrite_if_not_empty {
            let value = self.select().items.get_highlighted_item_name().unwrap_or_default().to_owned();
            self.select_mut().set_value(value);
            self.select_mut().items.list.highlight_item_by_uid(&uid);
            self.step_mut().validate();
        }
    }

    fn can_advance_to_next_step(&self) -> bool {
        self.step().has_valid_value() && self.index + 1 < self.steps.len()
    }

    fn next_step(&mut self) -> bool {
        if !self.can_advance_to_next_step() {
            return false;
        }

        if self.steps[self.index + 1].requires_previous_value() {
            let value = self.select().value().to_owned();
            self.steps[self.index + 1].select.set_value(value);
        }

        let is_highlighted = self.select().is_accept_button_highlighted();

        let prompt_end = self.app_data.borrow().config.symbols.prompt.right;
        let prompt = format!(
            "{0}{1}{prompt_end}{2}",
            self.build_prev_prompt(),
            self.select().value(),
            self.steps[self.index + 1].prompt.as_deref().unwrap_or(prompt_end)
        );

        self.index += 1;
        self.select_mut().set_prompt(prompt);
        self.select_mut().highlight_accept_button(is_highlighted);
        self.step_mut().validate();

        if !self.step().required && self.select().value().is_empty() {
            self.select_mut().items.unhighlight_item();
        }

        true
    }

    fn prev_step(&mut self) {
        let is_highlighted = self.select().is_accept_button_highlighted();

        self.index -= 1;
        self.select_mut().highlight_accept_button(is_highlighted);
    }

    fn build_prev_prompt(&self) -> String {
        let mut result = String::new();
        let prompt_end = self.app_data.borrow().config.symbols.prompt.right;
        for step in self.steps.iter().take(self.index) {
            result.push_str(step.select.value());
            result.push_str(prompt_end);
        }

        result
    }

    fn build_response(&self) -> Vec<String> {
        self.steps.iter().map(|s| s.select.value().to_owned()).collect()
    }

    fn process_enter_key(&mut self, overwrite_if_not_empty: bool) -> ResponseEvent {
        self.insert_highlighted_value(overwrite_if_not_empty);

        if self.step().has_valid_value() && (self.steps.len() == 1 || !self.next_step()) {
            self.is_visible = false;

            if self.steps.len() == self.index + 1
                && let Some(response) = self.response.take()
            {
                return (response)(self.build_response());
            }

            if let Some(index) = self.select().items.list.get_highlighted_item_index() {
                return self.select().items.list[index].data.response.clone();
            }
        }

        ResponseEvent::Handled
    }
}

impl Responsive for CommandPalette {
    fn process_event(&mut self, event: &TuiEvent) -> ResponseEvent {
        if self.app_data.has_binding(event, KeyCommand::CommandPaletteReset) {
            if self.index > 0 {
                self.prev_step();
                return ResponseEvent::Handled;
            } else if !self.select().value().is_empty() {
                self.select_mut().reset();
                return ResponseEvent::Handled;
            }
        }

        if self.app_data.has_binding(event, KeyCommand::NavigateBack)
            || (self.is_mouse_menu && self.app_data.has_binding(event, KeyCommand::MouseMenuOpen))
        {
            self.is_visible = false;
            return ResponseEvent::Handled;
        }

        if event.is_out(MouseEventKind::LeftClick, self.select().area())
            || (event.is_out(MouseEventKind::RightClick, self.select().area()) && self.is_mouse_menu)
        {
            self.is_visible = false;
            return if self.is_mouse_menu {
                ResponseEvent::NotHandled
            } else {
                ResponseEvent::Handled
            };
        }

        if self.app_data.has_binding(event, KeyCommand::NavigateComplete) {
            self.insert_highlighted_value(true);
            return ResponseEvent::Handled;
        }

        if let Some(line) = event.get_line_no(MouseEventKind::LeftClick, KeyModifiers::NONE, self.select().items_area()) {
            self.select_mut().items.highlight_item_by_line(line);
            return self.process_enter_key(true);
        }

        if self.app_data.has_binding(event, KeyCommand::NavigateInto) {
            return self.process_enter_key(self.select().has_last_key_highlighted());
        }

        let response = self.select_mut().process_event(event);
        if response == ResponseEvent::Accepted {
            return self.process_enter_key(false);
        }

        if self.is_mouse_menu && event.is_out(MouseEventKind::Moved, self.select().items_area()) {
            self.select_mut().items.unhighlight_item();
        }

        self.step_mut().validate();

        response
    }
}

/// Builder for the command palette [`Step`].
pub struct StepBuilder {
    actions: Option<ActionsList>,
    initial_value: Option<String>,
    prompt: Option<String>,
    validators: Vec<InputValidator>,
    colors: SelectColors,
    clipboard: Option<SharedClipboard>,
    copy_previous: bool,
    required: bool,
}

impl StepBuilder {
    /// Creates new input [`Step`] builder.
    pub fn input(initial_value: impl Into<String>) -> Self {
        Self {
            actions: None,
            initial_value: Some(initial_value.into()),
            prompt: None,
            validators: Vec::new(),
            colors: SelectColors::default(),
            clipboard: None,
            copy_previous: false,
            required: true,
        }
    }

    /// Creates new actions [`Step`] builder.
    pub fn actions(actions: ActionsList) -> Self {
        Self {
            actions: Some(actions),
            initial_value: None,
            prompt: None,
            validators: Vec::new(),
            colors: SelectColors::default(),
            clipboard: None,
            copy_previous: false,
            required: true,
        }
    }

    /// Adds validator to the [`Step`].
    pub fn with_validator(mut self, validator: ValidatorKind) -> Self {
        self.validators.push(InputValidator::new(validator));
        self
    }

    /// Adds custom prompt to the [`Step`].
    pub fn with_prompt(mut self, prompt: &str) -> Self {
        self.prompt = Some(prompt.to_owned());
        self
    }

    /// Adds custom select colors to the step.
    pub fn with_colors(mut self, colors: SelectColors) -> Self {
        self.colors = colors;
        self
    }

    /// Copies the previous step's value as this step's initial value.
    pub fn with_copy_previous(mut self, copy_previous: bool) -> Self {
        self.copy_previous = copy_previous;
        self
    }

    /// Marks this step's value as required (rejects empty input).
    pub fn with_required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    /// Adds clipboard functionality to the step.
    pub fn with_clipboard(mut self, clipboard: Option<SharedClipboard>) -> Self {
        self.clipboard = clipboard;
        self
    }

    /// Builds [`Step`] instance.
    pub fn build(self, app_data: &SharedAppData) -> Step {
        let prompt_end = app_data.borrow().config.symbols.prompt.right;
        let prompt = self.prompt.map(|label| format!("{label}{prompt_end}"));
        let caption = format!(" {} ", app_data.borrow().config.symbols.accept.raw);
        let list = self.actions.unwrap_or_default();
        let mut select = Select::new(list, self.colors, false, true)
            .with_prompt(prompt_end)
            .with_required(self.required)
            .with_accept_button(caption, app_data.borrow().is_mouse_enabled)
            .with_clipboard(self.clipboard);
        select.set_error_mode(ErrorHighlightMode::Value);
        if let Some(initial_value) = self.initial_value {
            select.set_value(initial_value);
        }

        Step {
            select,
            prompt,
            validators: self.validators,
            copy_previous: self.copy_previous,
            required: self.required,
        }
    }
}

/// Step for the Command Palette.
pub struct Step {
    select: Select<ActionsList>,
    prompt: Option<String>,
    validators: Vec<InputValidator>,
    copy_previous: bool,
    required: bool,
}

impl Step {
    /// Creates new [`Step`] instance.
    fn new(app_data: &AppData, list: ActionsList) -> Self {
        let colors = app_data.theme.colors.command_palette.clone();
        let caption = format!(" {} ", app_data.config.symbols.accept.raw);
        Self {
            select: Select::new(list, colors, false, true)
                .with_prompt(app_data.config.symbols.prompt.right)
                .with_required(true)
                .with_error_mode(ErrorHighlightMode::Value)
                .with_accept_button(caption, app_data.is_mouse_enabled)
                .with_clipboard(app_data.get_clipboard()),
            prompt: None,
            validators: Vec::new(),
            copy_previous: false,
            required: true,
        }
    }

    /// Validates the current step using associated validators.
    fn validate(&mut self) -> bool {
        if !self.validators.is_empty() {
            let value = self.select.value();
            for validator in &mut self.validators {
                if let Err(error_index) = validator.validate(value) {
                    self.select.set_error(Some(error_index));
                    return false;
                }
            }
        }

        self.select.set_error(None);
        true
    }

    /// Returns `true` if this step requires previous value.
    fn requires_previous_value(&self) -> bool {
        self.copy_previous && self.select.value().is_empty()
    }

    /// Returns `true` if step has valid value.
    fn has_valid_value(&self) -> bool {
        (!self.required && self.select.value().is_empty()) || (!self.select.has_error() && !self.select.value().is_empty())
    }
}
