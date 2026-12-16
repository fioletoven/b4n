use b4n_config::{PluginInputType, PluginRef};
use b4n_kube::plugins::PluginContext;
use b4n_kube::{DrainOptions, ResourceRef, ResourceTag};
use b4n_tui::widgets::{Button, CheckBox, Dialog, Selector, TextBox, ValidatorKind};
use b4n_tui::{EphemeralContainer, ResponseEvent};
use ratatui::layout::Position;
use std::collections::HashMap;

use crate::core::{SharedAppData, SharedAppDataExt};
use crate::ui::views::common;
use crate::ui::views::resources::ResourcesTable;

/// Creates new read-only mode disable confirmation dialog.
pub fn new_read_only_dialog(app_data: &SharedAppData) -> Dialog {
    let data = app_data.borrow();
    let colors = &data.theme.colors.modal;

    Dialog::new(
        "Are you sure you want to disable read-only mode?".to_owned(),
        vec![
            Button::new("Disable", ResponseEvent::Action("read_write"), colors.btn_delete.clone()),
            Button::new("Cancel", ResponseEvent::Cancelled, colors.btn_cancel.clone()),
        ],
    )
    .with_colors(colors.text)
}

/// Creates new resource delete confirmation dialog.
pub fn new_delete_dialog(app_data: &SharedAppData, position: Option<Position>) -> Dialog {
    let colors = &app_data.borrow().theme.colors.modal;
    let sym = &app_data.borrow().config.symbols;

    Dialog::new(
        "Are you sure you want to delete the selected resources?".to_owned(),
        vec![
            Button::new("Delete", ResponseEvent::Action("delete"), colors.btn_delete.clone()),
            Button::new("Cancel", ResponseEvent::Cancelled, colors.btn_cancel.clone()),
        ],
    )
    .with_colors(colors.text)
    .with_checkboxes(vec![
        CheckBox::new(0, "Terminate immediately", false, colors.checkbox.clone(), sym),
        CheckBox::new(1, "Remove finalizers before deletion", false, colors.checkbox.clone(), sym),
    ])
    .with_selectors(vec![Selector::new(
        0,
        "Propagation policy:",
        &["None", "Background", "Foreground", "Orphan"],
        &colors.selector,
        sym,
    )])
    .with_highlighted_position(position)
}

/// Creates a confirmation dialog for the pods to sanitize.
pub fn new_sanitize_dialog(app_data: &SharedAppData, position: Option<Position>, namespace: &str) -> Dialog {
    let data = app_data.borrow();
    let colors = &data.theme.colors.modal;
    let sym = &data.config.symbols;

    Dialog::new(
        format!("Delete all succeeded and failed pods matching the active filter in '{namespace}'?"),
        vec![
            Button::new("Sanitize", ResponseEvent::SanitizePods, colors.btn_delete.clone()),
            Button::new("Cancel", ResponseEvent::Cancelled, colors.btn_cancel.clone()),
        ],
    )
    .with_colors(colors.text)
    .with_textboxes(vec![
        TextBox::new(0, "Type 'yes' to confirm:", 30, colors.textbox.clone(), sym)
            .with_clipboard(data.get_clipboard())
            .with_validator(ValidatorKind::StringOneOf(vec!["yes".to_owned()])),
    ])
    .with_highlighted_position(position)
    .with_focus(2)
    .with_submit_on_enter(true)
}

/// Creates a confirmation dialog for changing node scheduling.
pub fn new_cordon_dialog(app_data: &SharedAppData, position: Option<Position>, name: String, cordon: bool) -> Dialog {
    let colors = &app_data.borrow().theme.colors.modal;
    let action = if cordon { "Cordon" } else { "Uncordon" };
    let effect = if cordon {
        "New pods will not be scheduled on this node. Existing pods will continue running."
    } else {
        "This node will be available for scheduling new pods again."
    };

    Dialog::new(
        format!("{action} node '{name}'?\n{effect}"),
        vec![
            Button::new(action, ResponseEvent::CordonNode(name, cordon), colors.btn_accent.clone()),
            Button::new("Cancel", ResponseEvent::Cancelled, colors.btn_cancel.clone()),
        ],
    )
    .with_colors(colors.text)
    .with_highlighted_position(position)
}

/// Creates a node drain confirmation dialog with safety options.
pub fn new_drain_node_dialog(app_data: &SharedAppData, position: Option<Position>, name: &str) -> Dialog {
    let data = app_data.borrow();
    let colors = &data.theme.colors.modal;
    let sym = &data.config.symbols;

    Dialog::new(
        format!("Drain node '{name}'?"),
        vec![
            Button::new("Drain", ResponseEvent::Action("drain"), colors.btn_delete.clone()),
            Button::new("Cancel", ResponseEvent::Cancelled, colors.btn_cancel.clone()),
        ],
    )
    .with_colors(colors.text)
    .with_textboxes(vec![
        TextBox::new(0, "Grace period (secs):", 30, colors.textbox.clone(), sym)
            .with_validator(ValidatorKind::Number(0, u32::MAX as usize)),
        TextBox::new(1, "Timeout (secs):     ", 30, colors.textbox.clone(), sym)
            .with_value("5")
            .with_validator(ValidatorKind::Number(0, u32::MAX as usize)),
    ])
    .with_checkboxes(vec![
        CheckBox::new(0, "Ignore DaemonSets", false, colors.checkbox.clone(), sym),
        CheckBox::new(1, "Delete emptyDir data", false, colors.checkbox.clone(), sym),
        CheckBox::new(2, "Force", false, colors.checkbox.clone(), sym),
        CheckBox::new(3, "Disable eviction", false, colors.checkbox.clone(), sym),
    ])
    .with_highlighted_position(position)
}

/// Confirms a rollback using the captured `ReplicaSet`, even if the table refreshes.
pub fn new_rollback_dialog(app_data: &SharedAppData, position: Option<Position>, resource: ResourceRef) -> Dialog {
    let colors = &app_data.borrow().theme.colors.modal;
    let name = resource.name.as_deref().unwrap_or_default();
    let namespace = resource.namespace.as_str();

    Dialog::new(
        format!("Roll back to ReplicaSet '{name}' in namespace '{namespace}'?"),
        vec![
            Button::new(
                "Roll back",
                ResponseEvent::RollbackDeployment(resource),
                colors.btn_delete.clone(),
            ),
            Button::new("Cancel", ResponseEvent::Cancelled, colors.btn_cancel.clone()),
        ],
    )
    .with_colors(colors.text)
    .with_highlighted_position(position)
}

/// Scales highlighted deployment to the specified replicas number.
pub fn new_scale_dialog(app_data: &SharedAppData, position: Option<Position>, resource: ResourceRef, replicas: i32) -> Dialog {
    let data = app_data.borrow();
    let colors = &data.theme.colors.modal;
    let sym = &data.config.symbols;

    Dialog::new(
        format!(
            "Scale Deployment '{}/{}'?",
            resource.namespace.as_str(),
            resource.name.as_deref().unwrap_or_default()
        ),
        vec![
            Button::new(
                "Scale",
                ResponseEvent::ScaleDeployment(resource, 0),
                colors.btn_accent.clone(),
            ),
            Button::new("Cancel", ResponseEvent::Cancelled, colors.btn_cancel.clone()),
        ],
    )
    .with_colors(colors.text)
    .with_textboxes(vec![
        TextBox::new(0, "Replicas:", 20, colors.textbox.clone(), sym)
            .with_value(replicas.to_string())
            .with_clipboard(data.get_clipboard())
            .with_validator(ValidatorKind::Required)
            .with_validator(ValidatorKind::StringExcept(vec![replicas.to_string()]))
            .with_validator(ValidatorKind::Number(0, i32::MAX as usize)),
    ])
    .with_highlighted_position(position)
    .with_focus(2)
    .with_submit_on_enter(true)
}

/// Creates a dialog asking the user whether to create a job from the highlighted cronjob.
pub fn new_trigger_cronjob_dialog(app_data: &SharedAppData, position: Option<Position>, resource: &str) -> Dialog {
    let colors = &app_data.borrow().theme.colors.modal;

    Dialog::new(
        format!("Create one-off Job from '{resource}'?"),
        vec![
            Button::new("Create", ResponseEvent::Action("create_job"), colors.btn_accent.clone()),
            Button::new("Cancel", ResponseEvent::Cancelled, colors.btn_cancel.clone()),
        ],
    )
    .with_colors(colors.text)
    .with_highlighted_position(position)
}

/// Creates new stop port forwarding rules dialog.
pub fn new_stop_port_forwards_dialog(app_data: &SharedAppData, position: Option<Position>, resource: &str) -> Dialog {
    let colors = &app_data.borrow().theme.colors.modal;

    Dialog::new(
        format!("Are you sure you want to stop all port forwarding rules for '{resource}'?"),
        vec![
            Button::new("Stop", ResponseEvent::Action("stop_port_forwards"), colors.btn_delete.clone()),
            Button::new("Cancel", ResponseEvent::Cancelled, colors.btn_cancel.clone()),
        ],
    )
    .with_colors(colors.text)
    .with_highlighted_position(position)
}

/// Creates a dialog asking the user whether to copy missing resource directories.
pub fn new_missing_resources_dialog(app_data: &SharedAppData, position: Option<Position>) -> Dialog {
    let colors = &app_data.borrow().theme.colors.modal;
    let sym = &app_data.borrow().config.symbols;

    Dialog::new(
        "The 'themes' and 'plugins' directories are missing from your data folder. \
         Would you like to initialize them with the default assets?"
            .to_owned(),
        vec![
            Button::new("Yes", ResponseEvent::Action("install_assets"), colors.btn_accent.clone()),
            Button::new("Cancel", ResponseEvent::Action("install_cancel"), colors.btn_cancel.clone()),
        ],
    )
    .with_colors(colors.text)
    .with_selectors(vec![
        Selector::new(0, "Font symbols:", &["plain", "powerline", "nerdfont"], &colors.selector, sym).with_selected(2),
        Selector::new(1, "Preferred theme:", &["default", "dark", "light"], &colors.selector, sym).with_selected(1),
    ])
    .with_backdrop_cancels(false)
    .with_highlighted_position(position)
}

/// Creates new dialog for run plugin confirmation.
pub fn new_run_plugin_dialog(app_data: &SharedAppData, position: Option<Position>, plugin: PluginRef) -> Dialog {
    let colors = &app_data.borrow().theme.colors;
    let sym = &app_data.borrow().config.symbols;
    let inputs = plugin.inputs.then(|| app_data.get_plugin_inputs(&plugin.id)).flatten();
    let message = if plugin.inputs {
        format!("Provide additional data for '{}':", plugin.name)
    } else {
        format!("Are you sure you want to run '{}'?", plugin.name)
    };

    let mut dialog = Dialog::new(
        message,
        vec![
            Button::new("Run", ResponseEvent::PluginAction(plugin), colors.modal.btn_delete.clone()),
            Button::new("Cancel", ResponseEvent::Cancelled, colors.modal.btn_cancel.clone()),
        ],
    )
    .with_colors(colors.modal.text)
    .with_highlighted_position(position);

    if let Some(inputs) = inputs {
        for (idx, input) in inputs.into_iter().enumerate() {
            match input.kind {
                PluginInputType::CheckBox => {
                    let colors = colors.modal.checkbox.clone();
                    let is_checked = input.options.len() == 2 && input.value.is_some_and(|v| input.options[1] == v);
                    dialog = dialog.with_checkboxes(vec![CheckBox::new(idx, input.label, is_checked, colors, sym)]);
                },
                PluginInputType::TextBox => {
                    let colors = colors.modal.textbox.clone();
                    let mut tb = TextBox::new(idx, input.label, 50, colors, sym)
                        .with_value(input.value.unwrap_or_default())
                        .with_clipboard(app_data.borrow().get_clipboard());
                    if input.required {
                        tb = tb.with_validator(ValidatorKind::Required);
                    }
                    dialog = dialog.with_textboxes(vec![tb]);
                },
                PluginInputType::Select => {
                    let colors = &colors.modal.selector;
                    let selected = input.value.and_then(|v| input.options.iter().position(|i| *i == v));
                    dialog = dialog.with_selectors(vec![
                        Selector::new(idx, input.label, &input.options, colors, sym).with_selected(selected.unwrap_or(0)),
                    ]);
                },
            }
        }
    }

    dialog
}

/// Builds plugin context enriched by the dialog inputs.
pub fn build_plugin_context(
    app_data: &SharedAppData,
    table: &ResourcesTable,
    dialog: &Dialog,
    plugin: &PluginRef,
) -> PluginContext {
    let mut resources = Vec::new();
    let mut values = Vec::new();
    let mut inputs = HashMap::new();

    if plugin.highlighted {
        if let Some(resource) = table.get_resource_ref(false) {
            resources.push(resource);
        }

        if let Some(result) = table.get_column_values() {
            values.push(result);
        }
    }

    if plugin.selected {
        resources.append(&mut table.get_selected_resources_ref(false));
        values.append(&mut table.get_selected_column_values());
    }

    if plugin.inputs
        && let Some(config) = app_data.get_plugin_inputs(&plugin.id)
    {
        for (idx, mut input) in config.into_iter().enumerate() {
            let value = match input.kind {
                PluginInputType::CheckBox => dialog.checkbox(idx).map(|cb| match input.options.as_slice() {
                    [_, _] => input.options.remove(usize::from(cb.is_checked)),
                    _ => cb.is_checked.to_string(),
                }),
                PluginInputType::TextBox => dialog.textbox(idx).map(|tb| tb.value().to_owned()),
                PluginInputType::Select => dialog.selector(idx).map(|sel| sel.selected().to_owned()),
            };

            if let Some(value) = value {
                inputs.insert(input.name.to_ascii_uppercase(), value);
            }
        }
    }

    let app_data = app_data.borrow();
    PluginContext {
        kubeconfig: app_data.history.kubeconfig_path().map(String::from).unwrap_or_default(),
        context: app_data.current.context.clone(),
        kind: app_data.current.resource.kind.clone(),
        namespace: app_data.current.namespace.clone(),
        resources,
        columns: table.get_column_names(),
        values,
        inputs,
    }
}

/// Builds modal dialog to inject ephemeral container.
pub fn new_inject_container_dialog(app_data: &SharedAppData, resource: &ResourceRef, tags: &[ResourceTag]) -> Dialog {
    let colors = &app_data.borrow().theme.colors.modal;
    let sym = &app_data.borrow().config.symbols;
    let image = &app_data.borrow().config.debug_images.first().cloned().unwrap_or_default();
    let except_names = common::get_all_containers_from_resource_tags(tags);
    let mut target_names = common::get_target_containers_from_resource_tags(tags);
    target_names.insert(0, "--none--".to_string());
    let idx_to_select = usize::from(target_names.len() > 1);

    Dialog::new(
        format!(
            "Inject ephemeral container into '{}':",
            resource.name.as_deref().unwrap_or_default()
        ),
        vec![
            Button::new("Inject Container", ResponseEvent::Action("inject"), colors.btn_accent.clone()),
            Button::new("Cancel", ResponseEvent::Cancelled, colors.btn_cancel.clone()),
        ],
    )
    .with_colors(colors.text)
    .with_textboxes(vec![
        TextBox::new(0, "Name:   ", 40, colors.textbox.clone(), sym)
            .with_value("debug")
            .with_clipboard(app_data.borrow().get_clipboard())
            .with_validator(ValidatorKind::Required)
            .with_validator(ValidatorKind::StringExcept(except_names))
            .with_validator(ValidatorKind::DnsLabel),
        TextBox::new(1, "Image:  ", 40, colors.textbox.clone(), sym)
            .with_value(image)
            .with_clipboard(app_data.borrow().get_clipboard())
            .with_validator(ValidatorKind::DockerImage)
            .with_button(format!(" {} ", sym.select.ch), "select_image"),
        TextBox::new(2, "Command:", 40, colors.textbox.clone(), sym)
            .with_clipboard(app_data.borrow().get_clipboard())
            .with_validator(ValidatorKind::ShellCommand),
    ])
    .with_selectors(vec![
        Selector::new(0, "Target: ", &target_names, &colors.selector, sym).with_selected(idx_to_select),
    ])
}

/// Returns new [`ResponseEvent::InjectContainer`] response built from the properties set in the modal dialog.
pub fn build_inject_container_response(modal: &Dialog, resource: ResourceRef) -> ResponseEvent {
    fn get_textbox_value(modal: &Dialog, idx: usize) -> String {
        modal.textbox(idx).map_or_else(String::new, |tb| tb.value().to_string())
    }

    let container = EphemeralContainer {
        name: get_textbox_value(modal, 0),
        image: get_textbox_value(modal, 1),
        command: get_textbox_value(modal, 2),
        target: modal
            .selector(0)
            .map(Selector::selected)
            .filter(|&s| s != "--none--")
            .map(String::from),
    };
    ResponseEvent::InjectContainer(resource, container)
}

/// Returns new [`DrainOptions`] object built from the properties set in the modal dialog.
pub fn build_drain_node_options(modal: &Dialog) -> Option<DrainOptions> {
    let grace = modal
        .textbox(0)
        .map(TextBox::value)
        .filter(|v| !v.is_empty())
        .map(str::parse::<u32>)
        .transpose();
    let timeout = modal.textbox(1).map_or("", TextBox::value).parse::<u32>();

    match (grace, timeout) {
        (Ok(grace_period_seconds), Ok(timeout_seconds)) => Some(DrainOptions {
            grace_period_seconds,
            timeout_seconds,
            ignore_daemonsets: modal.checkbox(0).is_some_and(|c| c.is_checked),
            delete_empty_dir_data: modal.checkbox(1).is_some_and(|c| c.is_checked),
            force: modal.checkbox(2).is_some_and(|c| c.is_checked),
            disable_eviction: modal.checkbox(3).is_some_and(|c| c.is_checked),
        }),
        _ => None,
    }
}
