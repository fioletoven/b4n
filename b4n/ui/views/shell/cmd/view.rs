use b4n_common::{DEFAULT_ERROR_DURATION, NotificationSink};
use b4n_config::Plugin;
use b4n_config::keys::KeyCommand;
use b4n_kube::ResourceRef;
use b4n_tui::widgets::{ActionItem, ActionsListBuilder, Button, Dialog};
use b4n_tui::{MouseEventKind, ResponseEvent, Responsive, TuiEvent};
use crossterm::event::{KeyCode, KeyModifiers};
use kube::api::TerminalSize;
use ratatui::{Frame, layout::Rect};
use std::rc::Rc;
use std::sync::{Arc, RwLock};
use tokio::runtime::Handle;
use tui_term::widget::Cursor;
use tui_term::{vt100, widget::PseudoTerminal};

use crate::core::{SharedAppData, SharedAppDataExt};
use crate::ui::presentation::ScreenSelection;
use crate::ui::views::shell::cmd::bridge::CmdBridge;
use crate::ui::views::shell::keys::{encode_key, encode_mouse};
use crate::ui::views::shell::terminal::{CursorShapeTracker, FrameExt, RectExt, draw_scrollbar};
use crate::ui::views::{ESCAPE_SEQUENCE_TIMEOUT, EscapeSequenceTracker, ScreenExt, get_layout_with_header};
use crate::ui::widgets::CommandPalette;
use crate::ui::{presentation::ContentHeader, views::View};

const SCROLLBACK_LEN: usize = 1_000;

/// External interactive commands view.
pub struct CmdView {
    app_data: SharedAppData,
    header: ContentHeader,
    bridge: CmdBridge,
    parser: Arc<RwLock<vt100::Parser>>,
    size: TerminalSize,
    command: String,
    scrollback_rows: usize,
    modal: Dialog,
    command_palette: CommandPalette,
    selection: ScreenSelection,
    area: Rect,
    alt_mode: EscapeSequenceTracker,
    auto_mouse: bool,
    pin_to_top: bool,
    keep_output: bool,
    keep_error: bool,
    is_finished: bool,
    is_app_mode: bool,
    is_mouse_enabled: bool,
    own_cursor: bool,
    cursor_shape: CursorShapeTracker,
    footer_tx: NotificationSink,
}

impl CmdView {
    /// Creates new [`CmdView`] instance.
    pub fn new(
        runtime: Handle,
        app_data: SharedAppData,
        plugin: Plugin,
        args: Vec<String>,
        footer_tx: NotificationSink,
        workspace: Rect,
    ) -> Self {
        let mut header = ContentHeader::new(Rc::clone(&app_data), false);
        header.set_title(plugin.name);
        header.set_icon(app_data.borrow().config.symbols.extension.ch);

        let area = get_layout_with_header(workspace)[1];
        let command = plugin.command;
        let selection = ScreenSelection::default().with_color(app_data.borrow().theme.colors.shell.select);
        let scrollback = app_data.borrow().config.terminal.scrollback_lines.unwrap_or(SCROLLBACK_LEN);
        let mut bridge = CmdBridge::new(runtime, area, scrollback);
        bridge.start(command.clone(), args, plugin.current_dir, area.to_terminal_size());
        let parser = bridge.get_parser();
        let own_cursor = app_data.borrow().config.terminal.system_cursor.is_none_or(|c| !c);

        app_data.disable_command(KeyCommand::ApplicationExit, true);
        app_data.disable_command(KeyCommand::MouseSupportToggle, true);
        set_hint(&app_data, &footer_tx, false);

        Self {
            app_data,
            header,
            bridge,
            parser,
            size: area.to_terminal_size(),
            command,
            scrollback_rows: 0,
            modal: Dialog::default(),
            command_palette: CommandPalette::default(),
            selection,
            area,
            alt_mode: EscapeSequenceTracker::new(ESCAPE_SEQUENCE_TIMEOUT),
            auto_mouse: plugin.interactive && plugin.auto_mouse,
            pin_to_top: plugin.keep_output && plugin.pin_to_top,
            keep_output: plugin.keep_output,
            keep_error: plugin.keep_error,
            is_finished: false,
            is_app_mode: false,
            is_mouse_enabled: false,
            own_cursor,
            cursor_shape: CursorShapeTracker::new(!own_cursor),
            footer_tx,
        }
    }

    /// Sets header for the view.
    pub fn with_header_data(mut self, resource_ref: Option<&ResourceRef>) -> Self {
        if let Some(resource) = resource_ref {
            self.header
                .set_data(resource.namespace.clone(), resource.kind.clone(), resource.name.clone(), None);
        } else {
            let data = &self.app_data.borrow().current;
            self.header
                .set_data(data.namespace.clone(), data.resource.kind.clone(), None, None);
        }
        self
    }

    fn show_command_palette(&mut self) {
        let copy_description = if self.selection.sorted().is_some() {
            "copies selection to clipboard"
        } else {
            "copies screen to clipboard"
        };
        let builder = ActionsListBuilder::default().with_back().with_quit().with_action(
            ActionItem::action("copy", "copy").with_description(copy_description),
            Some(KeyCommand::ContentCopy),
        );
        let actions = builder.build(
            Some(&self.app_data.borrow().key_bindings),
            Some(&self.app_data.borrow().config.symbols),
        );
        self.command_palette = CommandPalette::new(Rc::clone(&self.app_data), actions, 65);
        self.command_palette.show();
    }

    fn show_mouse_menu(&mut self, x: u16, y: u16) -> ResponseEvent {
        if !self.bridge.is_running() && !self.keep_output() {
            return ResponseEvent::Handled;
        }

        let mut builder = ActionsListBuilder::default();
        if self.bridge.is_finished() {
            builder.add_menu_action(ActionItem::menu(100, '󰕍', "back", "back"));
        } else {
            builder = builder
                .with_menu_action(ActionItem::menu(2, '󰆒', "paste", "paste"))
                .with_menu_action(ActionItem::menu(100, '', "close", "close"));
        }

        let is_mouse_allowed = self.bridge.is_mouse_enabled().unwrap_or(false);
        let is_selected = self.selection.sorted().is_some();

        if !self.is_mouse_enabled {
            let copy = if is_selected { "selection" } else { "all" };
            builder.add_menu_action(ActionItem::menu(1, '󰆏', format!("copy ␝{copy}␝"), "copy"));
        }

        if is_mouse_allowed {
            if self.is_mouse_enabled {
                builder.add_menu_action(ActionItem::menu(3, '󰍾', "release mouse", "mouse_off"));
            } else {
                builder.add_menu_action(ActionItem::menu(3, '󰍽', "capture mouse", "mouse_on"));
            }
        }

        let actions = builder.build(None, None);
        let width = u16::try_from(actions.max_item_len() + 6).unwrap_or(26).max(15);

        self.command_palette =
            CommandPalette::new(Rc::clone(&self.app_data), actions, width).to_mouse_menu(self.app_data.has_nerd_font());
        self.command_palette.show_at((x.saturating_sub(3), y).into());

        ResponseEvent::Handled
    }

    fn process_command_palette_event(&mut self, event: &TuiEvent) -> ResponseEvent {
        let response = self.command_palette.process_event(event);
        if let ResponseEvent::Action(action) = response {
            return match action {
                "paste" => self.insert_from_clipboard(),
                "copy" => self.copy_to_clipboard(),
                "mouse_on" => self.enable_mouse(true),
                "mouse_off" => self.enable_mouse(false),
                "close" => self.ask_close_forcibly(),
                "back" => ResponseEvent::Cancelled,
                _ => response,
            };
        }
        response
    }

    fn copy_to_clipboard(&mut self) -> ResponseEvent {
        if let Ok(parser) = self.parser.read() {
            parser
                .screen()
                .copy_to_clipboard(&mut self.app_data, &mut self.selection, &self.footer_tx);
        }

        self.selection.reset();
        ResponseEvent::Handled
    }

    /// Inserts clipboard text to the currently running command.
    fn insert_from_clipboard(&mut self) -> ResponseEvent {
        if !self.bridge.is_running() {
            return ResponseEvent::Handled;
        }

        let clipboard = self.app_data.borrow().get_clipboard();
        if let Some(text) = clipboard.and_then(|c| c.borrow_mut().get_text().ok()) {
            self.selection.reset();
            self.bridge.send(text.replace("\r\n", "\n").into_bytes());
        }

        ResponseEvent::Handled
    }

    /// Displays a confirmation dialog to forcibly close the command.
    fn ask_close_forcibly(&mut self) -> ResponseEvent {
        if self.bridge.is_running() {
            self.modal = self.new_close_dialog();
            self.modal.show();
        }

        ResponseEvent::Handled
    }

    fn new_close_dialog(&self) -> Dialog {
        let colors = &self.app_data.borrow().theme.colors;
        Dialog::new(
            format!(
                "You are about to close '{}' while it is still running. \
                 The process will be terminated.",
                self.command
            ),
            vec![
                Button::new("Terminate", ResponseEvent::Cancelled, colors.modal.btn_delete.clone()),
                Button::new("Cancel", ResponseEvent::Action("cancel"), colors.modal.btn_cancel.clone()),
            ],
        )
        .with_width(65)
        .with_colors(colors.modal.text)
    }

    fn set_scrollback(&mut self, offset: u16, is_up: bool) -> ResponseEvent {
        if is_up {
            self.scrollback_rows = self.scrollback_rows.saturating_add(usize::from(offset));
        } else {
            self.scrollback_rows = self.scrollback_rows.saturating_sub(usize::from(offset));
        }

        self.update_scrollback();
        ResponseEvent::Handled
    }

    fn reset_scrollback(&mut self, is_up: bool) -> ResponseEvent {
        if is_up {
            self.scrollback_rows = usize::MAX;
        } else {
            self.scrollback_rows = 0;
        }

        self.update_scrollback();
        ResponseEvent::Handled
    }

    fn update_scrollback(&mut self) {
        if let Ok(mut parser) = self.parser.write() {
            parser.screen_mut().set_scrollback(self.scrollback_rows);
            self.scrollback_rows = parser.screen().scrollback();
        }
    }

    fn enable_mouse(&mut self, is_enabled: bool) -> ResponseEvent {
        self.is_mouse_enabled = is_enabled;
        if is_enabled {
            self.footer_tx.show_hint(" Double right-click to open mouse menu");
        } else {
            set_hint(&self.app_data, &self.footer_tx, self.alt_mode.is_active());
        }

        ResponseEvent::Handled
    }

    fn keep_output(&self) -> bool {
        self.keep_output || (self.keep_error && self.bridge.has_error())
    }

    fn hide_cursor(&self) -> bool {
        self.bridge.is_finished() || self.command_palette.is_visible || self.modal.is_visible
    }

    fn process_cmd_event(&mut self, event: &TuiEvent) -> ResponseEvent {
        let TuiEvent::Key(key) = event else {
            return ResponseEvent::Handled;
        };

        if self.bridge.is_finished() || key.modifiers == KeyModifiers::CONTROL {
            match key.code {
                KeyCode::Home => return self.reset_scrollback(true),
                KeyCode::Up => return self.set_scrollback(1, true),
                KeyCode::PageUp => return self.set_scrollback(self.size.height, true),
                KeyCode::Down => return self.set_scrollback(1, false),
                KeyCode::PageDown => return self.set_scrollback(self.size.height, false),
                KeyCode::End => return self.reset_scrollback(false),
                _ => (),
            }
        }

        let is_app_mode = self.bridge.is_application_mode().unwrap_or(self.is_app_mode);

        if self.bridge.is_running()
            && let Some(bytes) = encode_key(key.code, key.modifiers, is_app_mode)
        {
            self.bridge.send(bytes);

            if self.scrollback_rows > 0 {
                self.reset_scrollback(false);
            }
        }

        ResponseEvent::Handled
    }
}

impl View for CmdView {
    fn process_tick(&mut self) -> ResponseEvent {
        self.cursor_shape.sync_shape(self.bridge.cursor_shape());

        if !self.is_finished && self.bridge.is_finished() {
            self.is_finished = true;
            self.footer_tx.hide_hint();

            if self.bridge.has_error() {
                self.footer_tx
                    .show_error(format!("'{}' exited with an error", self.command), DEFAULT_ERROR_DURATION);
            }

            if !self.keep_output() {
                return ResponseEvent::Cancelled;
            }

            if self.pin_to_top {
                self.pin_to_top = false;
                self.reset_scrollback(true);
            }
        }

        if let Some(mouse_enabled) = self.bridge.is_mouse_enabled() {
            if self.is_mouse_enabled && !mouse_enabled {
                return self.enable_mouse(false);
            }

            if self.auto_mouse && mouse_enabled {
                self.auto_mouse = false;
                return self.enable_mouse(true);
            }
        }

        if let Some(event) = self.alt_mode.get_recorded_event(false) {
            self.process_cmd_event(&event);
        }

        ResponseEvent::Handled
    }

    fn process_disconnection(&mut self) {
        // pass
    }

    fn process_event(&mut self, event: &TuiEvent) -> ResponseEvent {
        if self.command_palette.is_visible {
            let result = self.process_command_palette_event(event);
            if result != ResponseEvent::NotHandled
                || (event.is_mouse(MouseEventKind::LeftClick) && self.selection.sorted().is_some())
            {
                return result;
            }
        }

        if self.modal.is_visible {
            return self.modal.process_event(event);
        }

        if self.bridge.is_finished() {
            if self.app_data.has_binding(event, KeyCommand::NavigateBack) {
                return ResponseEvent::Cancelled;
            }

            if self.app_data.has_binding(event, KeyCommand::CommandPaletteOpen) {
                self.show_command_palette();
                return ResponseEvent::Handled;
            }

            if self.app_data.has_binding(event, KeyCommand::ContentCopy) {
                self.copy_to_clipboard();
                return ResponseEvent::Handled;
            }
        }

        if self.alt_mode.consume_active() {
            set_hint(&self.app_data, &self.footer_tx, self.alt_mode.is_active());
            if self.app_data.has_binding(event, KeyCommand::ShellEscape) {
                return self.ask_close_forcibly();
            }
        }

        if self.app_data.has_binding(event, KeyCommand::ShellEscape) {
            if let Some(prev_event) = self.alt_mode.record_event(event) {
                return self.process_cmd_event(&prev_event);
            }

            set_hint(&self.app_data, &self.footer_tx, self.alt_mode.is_active());
            return ResponseEvent::Handled;
        }

        if !self.is_mouse_enabled
            && let Ok(parser) = self.parser.read()
        {
            self.selection.process_screen_event(event, parser.screen(), self.area);
        }

        if let TuiEvent::Mouse(mouse) = event {
            if self.is_mouse_enabled {
                if mouse.kind == MouseEventKind::RightDoubleClick {
                    return self.show_mouse_menu(mouse.column, mouse.row);
                }

                if let Some(bytes) = encode_mouse(mouse.kind, mouse.column, mouse.row, self.area, mouse.modifiers) {
                    self.bridge.send(bytes);
                }

                return ResponseEvent::Handled;
            }

            return match mouse.kind {
                MouseEventKind::ScrollUp => self.set_scrollback(3, true),
                MouseEventKind::ScrollDown => self.set_scrollback(3, false),
                MouseEventKind::RightClick => self.show_mouse_menu(mouse.column, mouse.row),
                _ => ResponseEvent::NotHandled,
            };
        }

        if let Some(prev_event) = self.alt_mode.get_recorded_event(true) {
            self.process_cmd_event(&prev_event);
        }

        self.process_cmd_event(event)
    }

    fn draw(&mut self, frame: &mut Frame<'_>, area: Rect, has_focus: bool) {
        let layout = get_layout_with_header(area);
        self.area = layout[1];

        self.header.draw(frame, layout[0]);

        if self.bridge.is_running() || (self.keep_output() && self.bridge.is_finished()) {
            if (self.size.width != layout[1].width || self.size.height != layout[1].height)
                && let Ok(mut parser) = self.parser.write()
            {
                parser.screen_mut().set_size(layout[1].height, layout[1].width);
                self.bridge.set_terminal_size(layout[1].width, layout[1].height);
                self.size = layout[1].to_terminal_size();
            }

            if self.pin_to_top {
                self.reset_scrollback(true);
            }

            if let Ok(mut parser) = self.parser.write() {
                let screen = parser.screen_mut();
                let cursor = Cursor::default().visibility(self.own_cursor && has_focus && !self.hide_cursor());
                let pseudo_term = PseudoTerminal::new(&*screen).cursor(cursor);

                frame.render_widget(pseudo_term, layout[1]);

                if !self.own_cursor && has_focus && !self.hide_cursor() && !screen.hide_cursor() {
                    frame.set_cursor_screen_position(screen, layout[1]);
                }

                draw_scrollbar(frame, layout[1], &self.app_data, screen);
            }

            if !self.is_mouse_enabled {
                frame.render_widget(&self.selection, layout[1]);
            }
        }

        self.command_palette.draw(frame, frame.area());
        self.modal.draw(frame, frame.area());
    }
}

impl Drop for CmdView {
    fn drop(&mut self) {
        self.bridge.stop();
        self.app_data.disable_command(KeyCommand::ApplicationExit, false);
        self.app_data.disable_command(KeyCommand::MouseSupportToggle, false);
        self.footer_tx.hide_hint();
    }
}

fn set_hint(app_data: &SharedAppData, footer_tx: &NotificationSink, is_alt_mode: bool) {
    let key = app_data.get_key_name(KeyCommand::ShellEscape).to_ascii_uppercase();
    let icon = app_data.borrow().config.symbols.hint.right;
    if is_alt_mode {
        footer_tx.show_hint(format!("{icon}Escape mode: press ␝{key}␝ to close"));
    } else {
        footer_tx.show_hint(format!("{icon}Double press ␝{key}␝ to activate escape mode"));
    }
}
