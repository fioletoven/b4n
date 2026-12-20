use b4n_config::keys::KeyCommand;
use b4n_kube::{ALL_NAMESPACES, CONTAINERS, EVENTS, NAMESPACES, Port, ResourceRef, ResourceTag, SECRETS, Scope};
use b4n_tui::table::Table;
use b4n_tui::widgets::{ActionItem, ActionItemKind, ActionsList, ActionsListBuilder, ValidatorKind};
use b4n_tui::{PluginsExt, ResponseEvent};
use std::rc::Rc;

use crate::core::SharedAppData;
use crate::kube::extensions::ActionsListBuilderExt;
use crate::kube::resources::pod::PF_COLUMN_NO;
use crate::ui::views::resources::ResourcesTable;
use crate::ui::widgets::{CommandPalette, StepBuilder};

/// Builds steps required to configure port forward for specified resource container.
pub fn build_port_forward_steps(app_data: &SharedAppData, resource: ResourceRef, list: &[Port]) -> CommandPalette {
    let icon = app_data.borrow().config.symbols.hint.right;
    let actions_list = ActionsListBuilder::from_resource_ports(list).build(None, None);
    CommandPalette::new(Rc::clone(app_data), actions_list, 65)
        .with_header(format!(
            "{icon}Add port forward for '{}' container:",
            resource.container.as_deref().unwrap_or_default()
        ))
        .with_prompt("container port")
        .with_validator(ValidatorKind::Number(0, 65_535))
        .with_step(
            StepBuilder::input("")
                .with_validator(ValidatorKind::Number(0, 65_535))
                .with_prompt("local port")
                .with_colors(app_data.borrow().theme.colors.command_palette.clone())
                .with_clipboard(app_data.borrow().get_clipboard())
                .with_copy_previous(true)
                .build(app_data),
        )
        .with_step(
            StepBuilder::input("127.0.0.1")
                .with_validator(ValidatorKind::IpAddr)
                .with_prompt("bind address")
                .with_colors(app_data.borrow().theme.colors.command_palette.clone())
                .with_clipboard(app_data.borrow().get_clipboard())
                .build(app_data),
        )
        .with_response(|v| build_port_forward_response(v, resource))
}

/// Builds command palette that allows to select container's image name.
pub fn build_image_select_palette(app_data: &SharedAppData, highlighted: &str) -> CommandPalette {
    let icon = app_data.borrow().config.symbols.hint.right;
    let actions = ActionsListBuilder::from_strings(&app_data.borrow().config.debug_images).build(None, None);
    CommandPalette::new(Rc::clone(app_data), actions, 65)
        .with_header(format!("{icon}Format: [registry/][namespace/]name[:tag][@digest]"))
        .with_prompt("image name")
        .with_validator(ValidatorKind::DockerImage)
        .with_highlighted(highlighted)
        .with_response(|_| ResponseEvent::Action("image_selected"))
}

/// Builds actions for creating new resource.
pub fn build_create_resource_actions(table: &ResourcesTable) -> ActionsList {
    let mut builder = ActionsListBuilder::default()
        .with_menu_action(ActionItem::action("full", "new_full").with_description("includes all available spec fields"))
        .with_menu_action(ActionItem::action("minimal", "new_minimal").with_description("includes only required spec fields"));

    if let Some(name) = table.list.table.get_highlighted_item_name()
        && (table.kind_plural() != NAMESPACES || name != ALL_NAMESPACES)
    {
        builder = builder.with_menu_action(
            ActionItem::action("duplicate", "new_clone")
                .with_description("uses highlighted resource spec")
                .with_aliases(["clone"]),
        );
    }

    builder.build(None, None)
}

/// Builds actions for mouse menu.
pub fn build_mouse_menu_actions(table: &ResourcesTable, is_read_only: bool) -> ActionsList {
    let is_selected = table.list.table.is_anything_selected();
    let highlighted_name = table.list.table.get_highlighted_item_name();
    let is_highlighted = highlighted_name.is_some_and(|n| n != ALL_NAMESPACES);
    let is_pods = table.is_pods();
    let is_containers = table.kind_plural() == CONTAINERS;
    let is_events = table.kind_plural() == EVENTS;

    let copy = if is_selected { "selected" } else { "all" };
    let mut builder = ActionsListBuilder::default()
        .with_menu_action(ActionItem::command_palette())
        .with_menu_action(ActionItem::menu(16, '󰆏', format!("copy ␝{copy}␝"), "copy"));

    if table.kind_plural() == NAMESPACES {
        builder.add_menu_action(
            ActionItem::new("quit ␝‼␝", ActionItemKind::Menu)
                .with_response(ResponseEvent::ExitApplication)
                .with_sort_id(100)
                .with_menu_icon(Some(''))
                .with_icon(None),
        );
    } else {
        builder.add_menu_action(ActionItem::menu(100, '󰕍', "back", "back"));
    }

    if !is_read_only && table.list.table.data.is_deletable && table.list.table.is_anything_selected() {
        let action = ActionItem::menu(14, '', "delete ␝selected␝", "").with_response(ResponseEvent::AskDeleteResources);
        builder.add_menu_action(action);
    }

    if is_highlighted {
        builder = builder
            .with_menu_action(ActionItem::menu(1, '', "YAML", "show_yaml"))
            .with_menu_action(ActionItem::menu(5, '', "describe", "describe"))
            .with_menu_action(ActionItem::menu(15, '󰆏', "copy ␝name␝", "copy_name"));

        if table.kind_plural() == SECRETS {
            builder.add_menu_action(ActionItem::menu(2, '', "YAML ␝decoded␝", "decode_yaml"));
        }

        if !is_read_only && table.is_nodes() {
            builder.add_menu_action(ActionItem::menu(18, '󰮓', "drain", "drain"));
            if table.has_resource_tag(&ResourceTag::Unschedulable) {
                builder.add_menu_action(ActionItem::menu(17, '󰝦', "uncordon", "uncordon"));
            } else {
                builder.add_menu_action(ActionItem::menu(7, '', "shell", "open_shell"));
                builder.add_menu_action(ActionItem::menu(17, '󰜺', "cordon", "cordon"));
            }
        }

        if !is_read_only && table.is_replica_sets() {
            builder.add_menu_action(ActionItem::menu(19, '󱞭', "rollback", "rollback"));
        }

        if !is_read_only && table.is_deployments() {
            builder.add_menu_action(ActionItem::menu(20, '󰐕', "scale", "scale"));
        }

        if is_containers || is_pods {
            builder = builder
                .with_menu_action(ActionItem::menu(3, '', "logs", "show_logs"))
                .with_menu_action(ActionItem::menu(4, '', "logs ␝previous␝", "show_plogs"));

            if !is_read_only && table.is_resource_running() {
                builder = builder
                    .with_menu_action(ActionItem::menu(6, '', "attach", "attach"))
                    .with_menu_action(ActionItem::menu(7, '', "shell", "open_shell"))
                    .with_menu_action(ActionItem::menu(8, '󱘖', "forward port", "port_forward"));

                if is_pods {
                    builder = builder
                        .with_menu_action(ActionItem::menu(10, '', "inject container", "inject"))
                        .with_menu_action(ActionItem::menu(11, '', "download files", "download"))
                        .with_menu_action(ActionItem::menu(11, '', "upload files", "upload"));
                }
            }

            if is_pods && has_highlighted_item_active_port_forward(table) {
                builder.add_menu_action(ActionItem::menu(9, '', "stop ␝port forwards␝", "ask_stop_port_forwards"));
            }
        }

        if !is_read_only && table.list.table.data.is_editable {
            builder.add_menu_action(ActionItem::menu(12, '', "edit", "edit_yaml"));
        }

        if !is_containers && !is_events {
            builder.add_menu_action(ActionItem::menu(97, '󰑏', "events", "show_events"));
        }

        if table.has_owner() {
            builder.add_menu_action(ActionItem::menu(98, '󰑏', "owner", "show_owner"));
        }

        if table.has_involved_object() {
            builder.add_menu_action(ActionItem::menu(99, '󰑏', "involved object", "show_involved"));
        }
    }

    if !is_read_only && !is_containers && !is_events && table.list.table.data.is_creatable {
        builder.add_menu_action(ActionItem::menu(13, '󰐕', "create new", "create"));
    }

    builder.build(None, None)
}

/// Builds actions for highlighted resource.
pub fn build_resources_actions(app_data: &SharedAppData, table: &ResourcesTable) -> ActionsList {
    let is_read_only = app_data.borrow().read_only;
    let is_selected = table.list.table.is_anything_selected();
    let is_highlighted = table.list.table.is_anything_highlighted();
    let is_pods = table.is_pods();
    let is_containers = table.kind_plural() == CONTAINERS;
    let is_events = table.kind_plural() == EVENTS;
    let is_deletable = is_selected && table.list.table.data.is_deletable;

    let mut builder = ActionsListBuilder::from_kinds(app_data.borrow().kinds.as_deref())
        .with_resources_actions(is_deletable && !is_read_only && !is_containers)
        .with_forwards()
        .with_filter_action("filter")
        .with_pin_filter_action("pin_filter")
        .with_actions(
            app_data
                .borrow()
                .plugins
                .to_actions(table.get_kind().as_str(), is_highlighted, is_selected, is_read_only),
        );

    if table.kind_plural() != NAMESPACES {
        builder.add_action(
            ActionItem::action("back", "back").with_description("returns to previous view"),
            Some(KeyCommand::NavigateBack),
        );
    }

    if table.can_clear_scope() {
        builder.add_action(
            ActionItem::action("clear scope", "clear_scope").with_description("shows all resources of this kind"),
            Some(KeyCommand::ScopeClear),
        );
    }

    if table.scope() == &Scope::Namespaced && !is_containers {
        builder = builder.with_namespace();
    }

    let selected = if is_selected { "selected" } else { "all" };
    builder.add_action(
        ActionItem::action("copy", "copy").with_description(&format!("copies {selected} resources to clipboard")),
        Some(KeyCommand::ContentCopy),
    );

    let action = if is_read_only { "disables" } else { "enables" };
    builder.add_action(
        ActionItem::action("read-only mode", "ro_toggle")
            .with_description(&format!("{action} read-only mode"))
            .with_aliases(["readonly"]),
        Some(KeyCommand::ReadOnlyToggle),
    );

    if !is_containers && !is_events {
        if is_highlighted {
            builder.add_action(
                ActionItem::action("show events", "show_events").with_description("shows events for highlighted resource"),
                Some(KeyCommand::EventsShow),
            );
        }

        if !is_read_only && table.list.table.data.is_creatable {
            builder.add_action(
                ActionItem::action("create", "create")
                    .with_description("creates new Kubernetes resource")
                    .with_aliases(["new", "add"]),
                Some(KeyCommand::YamlCreate),
            );
        }
    }

    if is_pods && !is_read_only && table.list.table.data.is_deletable {
        builder.add_action(
            ActionItem::action("sanitize", "sanitize").with_description("deletes all succeeded and failed pods"),
            Some(KeyCommand::PodsSanitize),
        );
    }

    if is_highlighted {
        builder = add_highlighted_actions(builder, table, is_containers, is_pods, is_read_only);
    }

    builder
        .with_aliases(&app_data.borrow().config.aliases)
        .build(Some(&app_data.borrow().key_bindings), Some(&app_data.borrow().config.symbols))
}

fn add_highlighted_actions(
    mut builder: ActionsListBuilder,
    table: &ResourcesTable,
    is_containers: bool,
    is_pods: bool,
    is_read_only: bool,
) -> ActionsListBuilder {
    builder = add_resource_actions(builder, table, is_containers, is_read_only);

    if !is_read_only && table.is_deployments() {
        builder.add_action(
            ActionItem::action("scale", "scale").with_description("sets number of deployment replicas"),
            Some(KeyCommand::DeploymentScale),
        );
    }

    if !is_read_only && table.is_replica_sets() {
        builder.add_action(
            ActionItem::action("rollback", "rollback")
                .with_description("restores owning deployment")
                .with_aliases(["undo", "restore"]),
            Some(KeyCommand::ReplicaSetRollback),
        );
    }

    if !is_read_only && table.is_cron_jobs() {
        builder.add_action(
            ActionItem::action("trigger", "create_job")
                .with_description("creates a Job from highlighted resource")
                .with_aliases(["run"]),
            Some(KeyCommand::CronJobTrigger),
        );
    }

    if !is_read_only && is_pods && table.is_resource_running() {
        builder = add_ephemeral_container_actions(builder);
        builder = add_file_transfer_actions(builder);
    }

    if is_containers || is_pods {
        builder = add_container_actions(builder, is_pods, is_read_only);
    }

    if !is_read_only && table.is_nodes() {
        builder = add_node_actions(builder, table.has_resource_tag(&ResourceTag::Unschedulable));
    }

    builder
}

fn add_resource_actions(
    mut builder: ActionsListBuilder,
    table: &ResourcesTable,
    is_containers: bool,
    is_read_only: bool,
) -> ActionsListBuilder {
    if table.kind_plural() == SECRETS {
        builder.add_action(
            ActionItem::action("decode", "decode_yaml").with_description("shows decoded YAML for highlighted secret"),
            Some(KeyCommand::YamlDecode),
        );
    }

    if !is_read_only && table.list.table.data.is_editable {
        builder.add_action(
            ActionItem::action("edit YAML", "edit_yaml")
                .with_description("shows YAML and switches to edit mode")
                .with_aliases(["yaml", "yml", "patch"]),
            Some(KeyCommand::YamlEdit),
        );
    }

    if table.has_owner() {
        builder.add_action(
            ActionItem::action("jump to owner", "show_owner").with_description("navigates to resource's owner"),
            Some(KeyCommand::OwnerShow),
        );
    }

    if table.has_involved_object() {
        builder.add_action(
            ActionItem::action("involved object", "show_involved").with_description("navigates to involved object"),
            Some(KeyCommand::InvolvedObjectShow),
        );
    }

    if table.has_consumers() {
        builder.add_action(
            ActionItem::action("used by", "show_used_by").with_description("shows highlighted resource consumers"),
            Some(KeyCommand::UsedByShow),
        );
    }

    builder
        .with_yaml(if is_containers {
            "shows YAML for container's resource"
        } else {
            "shows YAML for highlighted resource"
        })
        .with_action(
            ActionItem::action("describe", "describe").with_description("describes highlighted resource"),
            Some(KeyCommand::DescribeOpen),
        )
}

fn add_node_actions(mut builder: ActionsListBuilder, is_unschedulable: bool) -> ActionsListBuilder {
    builder.add_action(
        ActionItem::action("drain", "drain").with_description("cordons and drains highlighted node"),
        Some(KeyCommand::NodeDrain),
    );

    if is_unschedulable {
        builder.with_action(
            ActionItem::action("uncordon", "uncordon").with_description("allows new pods to schedule"),
            Some(KeyCommand::NodeUncordon),
        )
    } else {
        builder
            .with_action(
                ActionItem::action("shell", "open_shell").with_description("opens privileged node shell"),
                Some(KeyCommand::ShellOpen),
            )
            .with_action(
                ActionItem::action("cordon", "cordon").with_description("prevents new pods from scheduling"),
                Some(KeyCommand::NodeCordon),
            )
    }
}

fn add_ephemeral_container_actions(builder: ActionsListBuilder) -> ActionsListBuilder {
    builder.with_action(
        ActionItem::action("inject container", "inject")
            .with_description("injects ephemeral container")
            .with_aliases(["ephemeral", "debug"]),
        Some(KeyCommand::ContainerInject),
    )
}

fn add_file_transfer_actions(builder: ActionsListBuilder) -> ActionsListBuilder {
    builder
        .with_action(
            ActionItem::action("download file", "download")
                .with_description("downloads files from container")
                .with_aliases(["file", "transfer"]),
            Some(KeyCommand::TransferFrom),
        )
        .with_action(
            ActionItem::action("upload file", "upload")
                .with_description("uploads files to container")
                .with_aliases(["file", "transfer"]),
            Some(KeyCommand::TransferTo),
        )
}

fn add_container_actions(mut builder: ActionsListBuilder, is_pods: bool, is_read_only: bool) -> ActionsListBuilder {
    if !is_read_only {
        builder.add_action(
            ActionItem::action("attach", "attach").with_description("attaches to container's main process"),
            Some(KeyCommand::ContainerAttach),
        );
        builder.add_action(
            ActionItem::action("shell", "open_shell").with_description("opens container shell"),
            Some(KeyCommand::ShellOpen),
        );
    }

    builder
        .with_logs(if is_pods { "shows pod logs" } else { "shows container logs" })
        .with_action(
            ActionItem::action("show previous logs", "show_plogs")
                .with_description(if is_pods {
                    "shows previous pod logs"
                } else {
                    "shows previous container logs"
                })
                .with_aliases(["previous"]),
            Some(KeyCommand::PreviousLogsOpen),
        )
        .with_action(
            ActionItem::action("forward port", "port_forward")
                .with_description("forwards container port")
                .with_aliases(["port", "pf"]),
            Some(KeyCommand::PortForwardsCreate),
        )
}

fn build_port_forward_response(mut input: Vec<String>, resource: ResourceRef) -> ResponseEvent {
    if input.len() == 3 {
        let container_port = input[0].parse::<u16>().unwrap_or_default();
        let local_port = input[1].parse::<u16>().unwrap_or_default();
        let address = input.pop().unwrap_or_default();
        ResponseEvent::PortForward(resource, container_port, local_port, address)
    } else {
        ResponseEvent::Handled
    }
}

fn has_highlighted_item_active_port_forward(table: &ResourcesTable) -> bool {
    let Some(resource) = table.list.table.get_highlighted_resource().and_then(|r| r.data.as_ref()) else {
        return false;
    };

    resource.extra_values.len() > PF_COLUMN_NO && resource.extra_values[PF_COLUMN_NO].raw_text().is_some_and(|t| !t.is_empty())
}
