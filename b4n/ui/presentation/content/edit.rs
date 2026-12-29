use b4n_config::keys::KeyCommand;
use b4n_config::{keys::KeyCombination, themes::TextColors};
use b4n_tui::{MouseEvent, MouseEventKind, ResponseEvent, TuiEvent};
use crossterm::event::KeyCode;
use ratatui::layout::{Position, Rect};
use ratatui::style::Color;
use ratatui::widgets::Widget;
use std::time::Instant;

use crate::core::{SharedAppData, SharedAppDataExt};
use crate::ui::presentation::Selection;
use crate::ui::presentation::content::{Content, search::ContentPosition};

/// Context for the content edit mode.
pub struct EditContext {
    pub was_enabled: bool,
    pub is_enabled: bool,
    pub is_modified: bool,
    pub cursor: ContentPosition,
    cursor_color: TextColors,
    app_data: SharedAppData,
    last_set_x: usize,
    last_key_press: Instant,
}

impl EditContext {
    /// Creates new [`EditContext`] instance.
    pub fn new(app_data: SharedAppData, cursor_color: TextColors) -> Self {
        Self {
            was_enabled: false,
            is_enabled: false,
            is_modified: false,
            cursor: ContentPosition::default(),
            cursor_color,
            app_data,
            last_set_x: 0,
            last_key_press: Instant::now(),
        }
    }

    /// Sets [`EditContext`] as enabled.
    pub fn enable<T: Content>(
        &mut self,
        page_start: ContentPosition,
        selection: Option<Selection>,
        cursor_start: Option<ContentPosition>,
        page_size: u16,
        content: &mut T,
    ) {
        self.was_enabled = true;
        self.is_enabled = true;
        if let Some(selection) = selection {
            self.cursor = get_cursor_pos_for_selection(content, selection.end, selection.is_end_after_start());
            self.constraint_cursor_position(false, content);
        } else if let Some(cursor_start) = cursor_start {
            self.cursor = cursor_start;
            self.constraint_cursor_position(false, content);
        } else if self.cursor.y < page_start.y {
            self.cursor.y = page_start.y;
            self.constraint_cursor_position(false, content);
        } else if self.cursor.y >= page_start.y + usize::from(page_size) {
            self.cursor.y = page_start.y + usize::from(page_size.saturating_sub(1));
            self.constraint_cursor_position(false, content);
        }
        self.last_set_x = self.cursor.x;
    }

    /// Process UI key/mouse event.
    pub fn process_event<T: Content>(
        &mut self,
        event: &TuiEvent,
        content: &mut T,
        page_start: ContentPosition,
        selection: Option<Selection>,
        area: Rect,
    ) -> (ResponseEvent, Option<Selection>) {
        if self.app_data.has_binding(event, KeyCommand::EditSelectAll) {
            let last = content.len().saturating_sub(1);
            self.cursor = ContentPosition::new(content.line_size(last), last);
            self.last_key_press = Instant::now();
            return (ResponseEvent::Handled, None);
        }

        match event {
            TuiEvent::Key(key) => {
                let (pos, restored_selection) = if self.app_data.has_key_binding(key, KeyCommand::EditUndo) {
                    let Some(result) = content.undo(selection) else {
                        return (ResponseEvent::NotHandled, None);
                    };
                    (CursorUpdate::at(result.0.x, result.0.y), result.1)
                } else if self.app_data.has_key_binding(key, KeyCommand::EditRedo) {
                    let Some(result) = content.redo(selection) else {
                        return (ResponseEvent::NotHandled, None);
                    };
                    (CursorUpdate::at(result.0.x, result.0.y), result.1)
                } else {
                    (self.process_key(key, content, selection, area), None)
                };
                self.apply_edit_cursor(pos, restored_selection.as_ref(), content);
                self.last_key_press = Instant::now();
                return (ResponseEvent::Handled, restored_selection);
            },
            TuiEvent::Mouse(mouse) => {
                if mouse.kind == MouseEventKind::LeftClick {
                    let pos = self.mouse_cursor_position(*mouse, page_start, area);
                    self.update_cursor_position(pos, content, true);
                } else {
                    if let Some(selection) = selection {
                        self.cursor = get_cursor_pos_for_selection(content, selection.end, selection.is_end_after_start());
                    }

                    return (ResponseEvent::NotHandled, None);
                }
            },
            TuiEvent::Command(command) => {
                if let Some((pos, restored_selection)) = self.process_command(*command, content, selection) {
                    self.apply_edit_cursor(pos, restored_selection.as_ref(), content);
                    return (ResponseEvent::Handled, restored_selection);
                }
            },
        }

        (ResponseEvent::Handled, None)
    }

    fn process_command<T: Content>(
        &mut self,
        command: KeyCommand,
        content: &mut T,
        selection: Option<Selection>,
    ) -> Option<(CursorUpdate, Option<Selection>)> {
        match command {
            KeyCommand::EditUndo | KeyCommand::EditRedo => {
                let (pos, sel) = if command == KeyCommand::EditUndo {
                    content.undo(selection)
                } else {
                    content.redo(selection)
                }?;
                Some((CursorUpdate::at(pos.x, pos.y), sel))
            },
            KeyCommand::EditCut => {
                if let Some(selection) = selection {
                    let start = selection.sorted().0;
                    content.remove_text(selection.clone(), Some(selection));
                    Some((CursorUpdate::at(start.x, start.y), None))
                } else {
                    let range = Selection::from_line_end(content.line_size(self.cursor.y), self.cursor.y);
                    content.remove_text(range, None);
                    Some((CursorUpdate::default(), None))
                }
            },
            _ => None,
        }
    }

    fn process_key<T: Content>(
        &mut self,
        key: &KeyCombination,
        content: &mut T,
        selection: Option<Selection>,
        area: Rect,
    ) -> CursorUpdate {
        if let Some(pos) = self.handle_lines_move(key, content, selection.as_ref()) {
            return pos;
        }

        if self.app_data.has_key_binding_ignore_shift(key, KeyCommand::EditWordLeft) {
            let new_x = content.word_start_left(self.cursor.x, self.cursor.y);
            return CursorUpdate::column(new_x);
        }

        if self.app_data.has_key_binding_ignore_shift(key, KeyCommand::EditWordRight) {
            let new_x = content.word_start_right(self.cursor.x, self.cursor.y);
            return CursorUpdate::column(new_x);
        }

        let is_cut = self.app_data.has_key_binding(key, KeyCommand::EditCut);
        if (is_hiding_selection_key(key) || is_cut)
            && let Some(selection) = selection
        {
            let start = selection.sorted().0;
            content.remove_text(selection.clone(), Some(selection));

            if key.code == KeyCode::Backspace || key.code == KeyCode::Delete || is_cut {
                return CursorUpdate::at(start.x, start.y);
            }

            self.cursor = start;
        }

        let is_del_line = self.app_data.has_key_binding(key, KeyCommand::EditDeleteLine);
        if is_cut || is_del_line {
            let range = Selection::from_line_end(content.line_size(self.cursor.y), self.cursor.y);
            content.remove_text(range, None);
            return CursorUpdate::default();
        }

        self.process_key_code(key.code, content, area)
    }

    fn process_key_code<T: Content>(&mut self, key: KeyCode, content: &mut T, area: Rect) -> CursorUpdate {
        match key {
            // insert character
            KeyCode::Char(c) => {
                content.insert_char(self.cursor, c);
                CursorUpdate::column(self.cursor.x + 1)
            },
            KeyCode::Tab => {
                content.insert_char(self.cursor, ' ');
                content.insert_char(self.cursor, ' ');
                CursorUpdate::column(self.cursor.x + 2)
            },
            KeyCode::Enter => {
                content.insert_char(self.cursor, '\n');
                let row = self.cursor.y + 1;
                let column = if self.last_key_press.elapsed().as_millis() > 10
                    && let Some(leading_spaces) = content.leading_spaces(self.cursor.y)
                {
                    for i in 0..leading_spaces {
                        content.insert_char(ContentPosition::new(i, row), ' ');
                    }
                    leading_spaces
                } else {
                    0
                };
                CursorUpdate::at(column, row)
            },

            // remove character
            KeyCode::Backspace | KeyCode::Delete => {
                if let Some(position) = content.remove_char(self.cursor, key == KeyCode::Backspace) {
                    CursorUpdate::at(position.x, position.y)
                } else {
                    CursorUpdate::default()
                }
            },

            // navigate horizontal
            KeyCode::Home => CursorUpdate::column(0),
            KeyCode::Left => match self.cursor.x.checked_sub(1) {
                Some(column) => CursorUpdate::column(column),
                None => CursorUpdate {
                    column: ColumnUpdate::PreviousLineEnd,
                    row: None,
                },
            },
            KeyCode::Right => CursorUpdate::column(self.cursor.x + 1),
            KeyCode::End => CursorUpdate::column(content.line_size(self.cursor.y)),

            // navigate vertical
            KeyCode::PageUp => CursorUpdate::row(self.cursor.y.saturating_sub(area.height.into())),
            KeyCode::Up => CursorUpdate::row(self.cursor.y.saturating_sub(1)),
            KeyCode::Down => CursorUpdate::row(self.cursor.y + 1),
            KeyCode::PageDown => CursorUpdate::row(self.cursor.y.saturating_add(area.height.into())),

            _ => CursorUpdate::default(),
        }
    }

    fn mouse_cursor_position(&self, mouse: MouseEvent, page_start: ContentPosition, area: Rect) -> CursorUpdate {
        let x = page_start.x.saturating_add(mouse.column.saturating_sub(area.x).into());
        let y = page_start.y.saturating_add(mouse.row.saturating_sub(area.y).into());
        CursorUpdate {
            column: if self.cursor.x == x {
                ColumnUpdate::Keep
            } else {
                ColumnUpdate::Set(x)
            },
            row: (self.cursor.y != y).then_some(y),
        }
    }

    fn handle_lines_move<T: Content>(
        &mut self,
        key: &KeyCombination,
        content: &mut T,
        selection: Option<&Selection>,
    ) -> Option<CursorUpdate> {
        let move_up = self.app_data.has_key_binding(key, KeyCommand::EditMoveUp);
        let move_down = self.app_data.has_key_binding(key, KeyCommand::EditMoveDown);

        if !move_up && !move_down {
            return None;
        }

        if let Some(selection) = selection {
            let sorted = selection.sorted();
            let line_count = i32::try_from(sorted.1.y - sorted.0.y + 1).unwrap_or_default();
            let mut cursor = selection.end;
            if cursor.x >= content.line_size(cursor.y) {
                cursor.x = 0;
                cursor.y += 1;
            } else {
                cursor.x += 1;
            }

            if move_up && sorted.0.y > 0 {
                content.move_line(sorted.0.y - 1, line_count, Some(selection.clone()));
                return Some(CursorUpdate::at(cursor.x, cursor.y.saturating_sub(1)));
            } else if move_down && sorted.1.y + 1 < content.len() {
                content.move_line(sorted.1.y + 1, -line_count, Some(selection.clone()));
                if cursor.y + 1 < content.len() {
                    return Some(CursorUpdate::at(cursor.x, cursor.y + 1));
                }
                return Some(CursorUpdate::at(content.line_size(cursor.y), cursor.y));
            }
        } else if move_up && self.cursor.y > 0 {
            content.swap_lines(self.cursor.y - 1, self.cursor.y, None);
            return Some(CursorUpdate::at(self.cursor.x, self.cursor.y.saturating_sub(1)));
        } else if move_down && self.cursor.y + 1 < content.len() {
            content.swap_lines(self.cursor.y, self.cursor.y + 1, None);
            return Some(CursorUpdate::at(self.cursor.x, self.cursor.y + 1));
        }

        Some(CursorUpdate::default())
    }

    fn apply_edit_cursor<T: Content>(&mut self, pos: CursorUpdate, selection: Option<&Selection>, content: &mut T) {
        let pos = if let Some(selection) = selection {
            let cursor = get_cursor_pos_for_selection(content, selection.end, selection.is_end_after_start());
            CursorUpdate::at(cursor.x, cursor.y)
        } else {
            pos
        };
        self.update_cursor_position(pos, content, false);
    }

    fn update_cursor_position<T: Content>(&mut self, mut pos: CursorUpdate, content: &mut T, is_mouse: bool) {
        match pos.column {
            ColumnUpdate::Keep => (),
            ColumnUpdate::Set(x) => {
                let row = pos.row.unwrap_or(self.cursor.y);
                let line_size = content.line_size(row);
                let next_row = row.saturating_add(1);
                if !is_mouse && x > line_size && next_row < content.len() {
                    self.cursor.x = 0;
                    pos.row = Some(next_row);
                } else {
                    self.cursor.x = x;
                }
            },
            ColumnUpdate::PreviousLineEnd => {
                if let Some(y) = self.cursor.y.checked_sub(1) {
                    self.cursor.y = y;
                    self.cursor.x = content.line_size(y);
                }
            },
        }

        if let Some(new_y) = pos.row {
            self.cursor.y = new_y;
        }

        let keeps_column = matches!(pos.column, ColumnUpdate::Keep);
        let use_last_x = keeps_column && pos.row.is_some() && !is_mouse;
        self.constraint_cursor_position(use_last_x, content);

        if !keeps_column {
            self.last_set_x = self.cursor.x;
        }
    }

    fn constraint_cursor_position<T: Content>(&mut self, use_last_x: bool, content: &mut T) {
        let lines_no = content.len();
        if self.cursor.y >= lines_no {
            self.cursor.y = lines_no.saturating_sub(1);
        }

        let line_size = content.line_size(self.cursor.y);
        if self.cursor.x > line_size {
            self.cursor.x = line_size;
        } else if use_last_x && self.cursor.x < self.last_set_x {
            self.cursor.x = self.last_set_x.min(line_size);
        }
    }
}

fn is_hiding_selection_key(key: &KeyCombination) -> bool {
    matches!(
        key.code,
        KeyCode::Char(_) | KeyCode::Tab | KeyCode::Enter | KeyCode::Backspace | KeyCode::Delete
    )
}

fn get_cursor_pos_for_selection<T: Content>(content: &T, end: ContentPosition, end_after_start: bool) -> ContentPosition {
    if !end_after_start {
        return end;
    }

    let line_len = content.line_size(end.y);
    if end.x < line_len {
        return ContentPosition { x: end.x + 1, y: end.y };
    }

    if end.y + 1 >= content.len() {
        ContentPosition { x: line_len, y: end.y }
    } else {
        ContentPosition { x: 0, y: end.y + 1 }
    }
}

/// Widget that draws cursor on the content.
pub struct ContentEditWidget<'a> {
    pub context: &'a EditContext,
    pub page_start: &'a ContentPosition,
}

impl<'a> ContentEditWidget<'a> {
    /// Creates new [`ContentEditWidget`] instance.
    pub fn new(context: &'a EditContext, page_start: &'a ContentPosition) -> Self {
        Self { context, page_start }
    }
}

impl Widget for ContentEditWidget<'_> {
    fn render(self, area: Rect, buf: &mut ratatui::prelude::Buffer)
    where
        Self: Sized,
    {
        if let Some(x) = self.context.cursor.x.checked_sub(self.page_start.x)
            && let Some(y) = self.context.cursor.y.checked_sub(self.page_start.y)
        {
            let cursor = Position {
                x: u16::try_from(x.saturating_add(area.x.into())).unwrap_or_default(),
                y: u16::try_from(y.saturating_add(area.y.into())).unwrap_or_default(),
            };

            if area.contains(cursor)
                && let Some(cell) = buf.cell_mut(cursor)
            {
                cell.bg = self.context.cursor_color.bg;
                if self.context.cursor_color.fg != Color::Reset {
                    cell.fg = self.context.cursor_color.fg;
                }
            }
        }
    }
}

enum ColumnUpdate {
    Keep,
    Set(usize),
    PreviousLineEnd,
}

struct CursorUpdate {
    column: ColumnUpdate,
    row: Option<usize>,
}

impl Default for CursorUpdate {
    fn default() -> Self {
        Self {
            column: ColumnUpdate::Keep,
            row: None,
        }
    }
}

impl CursorUpdate {
    fn at(column: usize, row: usize) -> Self {
        Self {
            column: ColumnUpdate::Set(column),
            row: Some(row),
        }
    }

    fn column(column: usize) -> Self {
        Self {
            column: ColumnUpdate::Set(column),
            row: None,
        }
    }

    fn row(row: usize) -> Self {
        Self {
            column: ColumnUpdate::Keep,
            row: Some(row),
        }
    }
}
