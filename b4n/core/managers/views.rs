use anyhow::Result;
use b4n_common::{DEFAULT_ERROR_DURATION, DEFAULT_MESSAGE_DURATION, IconKind, NotificationSink};
use b4n_config::keys::KeyCommand;
use b4n_kube::client::KubernetesClient;
use b4n_kube::plugins::PluginContext;
use b4n_kube::{
    ALL_NAMESPACES, ContainerRef, DrainOptions, Namespace, PODS, Port, PropagationPolicy, ResourceRef, ResourceRefFilter,
    ResourceTag,
};
use b4n_tasks::commands::{
    CommandResult, DeleteResourcesOptions, GetNewResourceYamlError, GetNewResourceYamlResult, InjectContainerError,
    ResourceYamlError, ResourceYamlResult, RunPluginError, RunPluginOutput, SetNewResourceYamlError, SetResourceYamlError,
    TransferFileError, TransferFileResult,
};
use b4n_tui::{MouseEventKind, ResponseEvent, Responsive, ToSelectData, TuiEvent};
use b4n_tui::{table::Table, table::ViewType, widgets::Footer};
use kube::{config::NamedContext, discovery::Scope};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use std::collections::HashMap;
use std::rc::Rc;

use crate::core::{SharedAppData, SharedAppDataExt, SharedBgWorker};
use crate::kube::resources::{ResourceItem, build_cache_key};
use crate::kube::{kinds::KindsList, resources::ResourcesList};
use crate::ui::views::{
    CmdView, DescribeView, ForwardsView, LogsView, LogsViewOptions, ResourcesView, ShellMode, ShellView, View, YamlView,
    update_read_only_icon,
};
use crate::ui::widgets::{Position, SideSelect};

pub struct ViewsManager {
    app_data: SharedAppData,
    worker: SharedBgWorker,
    resources: ResourcesView,
    ns_selector: SideSelect<ResourcesList>,
    res_selector: SideSelect<KindsList>,
    view: Option<Box<dyn View>>,
    footer: Footer,
    workspace: Rect,
    areas: Vec<Rect>,
}

impl ViewsManager {
    pub fn new(app_data: SharedAppData, worker: SharedBgWorker, resources: ResourcesView, footer: Footer) -> Self {
        let ns_selector = SideSelect::new(Rc::clone(&app_data), ResourcesList::default(), Position::Left, 30)
            .with_name("NAMESPACE", "NAMESPACES")
            .with_result(ResponseEvent::ChangeNamespace)
            .with_quick_highlight(ALL_NAMESPACES);
        let res_selector = SideSelect::new(Rc::clone(&app_data), KindsList::default(), Position::Right, 40)
            .with_name("RESOURCE", "RESOURCES")
            .with_result(ResponseEvent::ChangeKind)
            .with_quick_highlight(PODS);
        set_command_palette_hint(footer.transmitter(), &app_data);

        Self {
            app_data,
            worker,
            resources,
            ns_selector,
            res_selector,
            view: None,
            footer,
            workspace: Rect::default(),
            areas: vec![Rect::default(), Rect::default()],
        }
    }

    /// Returns footer transmitter.
    pub fn footer(&self) -> &NotificationSink {
        self.footer.transmitter()
    }

    /// Updates all lists with observed resources.
    pub fn update_lists(&mut self) {
        if !self.worker.borrow().resources.is_running() {
            return;
        }

        {
            let mut worker = self.worker.borrow_mut();

            // If this is not a built-in Kubernetes API group, wait for the CRD list to become ready
            // before polling anything else. This ensures that the header for the current resource
            // (if it is a custom resource) is shown only after all columns are known.
            let is_crds_list_ready = worker.ensure_crds_list_is_ready();
            if !worker.resources.observed_kind().is_builtin() && !is_crds_list_ready {
                return;
            }

            worker.update_crds_list();
            worker.update_statistics();

            if worker.update_discovery_list() {
                self.res_selector.select.items.update(worker.get_kinds_list(), 1, false);
                self.app_data.borrow_mut().kinds = Some(self.res_selector.select.items.to_vec());
            }

            self.resources.update_error_state(worker.resources.has_api_error());
        }

        while self.app_data.has_frame_budget()
            && let Some(update_result) = { self.worker.borrow_mut().namespaces.try_next() }
        {
            self.ns_selector.select.items.update(*update_result);
        }

        while self.app_data.has_frame_budget()
            && let Some(update_result) = { self.worker.borrow_mut().resources.try_next() }
        {
            self.resources.update_resources_list(*update_result);
        }

        self.resources.update_statistics();
    }

    /// Draws visible views on the provided frame area.
    pub fn draw(&mut self, frame: &mut ratatui::Frame<'_>) {
        let layout = Footer::get_layout(frame.area());
        self.workspace = layout[0];
        self.footer.show_breadcrumb_trail(self.view.is_none());
        self.footer.draw(
            frame,
            layout[1],
            &self.app_data.borrow().theme,
            &self.app_data.borrow().config.symbols,
        );

        let has_focus =
            !self.footer.is_message_history_visible() && !self.ns_selector.is_visible() && !self.res_selector.is_visible();
        if let Some(view) = &mut self.view {
            view.draw(frame, layout[0], has_focus);
        } else {
            self.resources.draw(frame, layout[0], has_focus);
        }

        self.draw_selectors(frame, layout[0]);
        self.footer.draw_history(
            frame,
            layout[0],
            &self.app_data.borrow().theme,
            &self.app_data.borrow().config.symbols,
        );
    }

    /// Draws namespace / resource selector located on the left / right of the views.
    fn draw_selectors(&mut self, frame: &mut ratatui::Frame<'_>, area: Rect) {
        if self.ns_selector.needs_draw() || self.res_selector.needs_draw() {
            let bottom = Layout::default()
                .direction(Direction::Vertical)
                .constraints(vec![Constraint::Length(1), Constraint::Fill(1)])
                .split(area);

            self.ns_selector.draw(frame, bottom[1]);
            self.res_selector.draw(frame, bottom[1]);
        }

        let top = area.y + 2;
        let height = area.height.saturating_sub(2);
        self.areas[0] = Rect::new(area.x + 1, top, 3, height);
        self.areas[1] = Rect::new(area.x + area.width.saturating_sub(4), top, 3, height);
    }

    /// Processes single TUI event.
    pub fn process_event(&mut self, event: &TuiEvent) -> ResponseEvent {
        if self.footer.is_message_history_visible() {
            if self.app_data.has_binding(event, KeyCommand::HistoryOpen)
                || self.app_data.has_binding(event, KeyCommand::NavigateBack)
            {
                self.footer.hide_message_history();
                return ResponseEvent::Handled;
            }

            if self.app_data.has_binding(event, KeyCommand::ContentCopy) {
                self.copy_footer_message();
            }

            return self.footer.process_event(event);
        }

        if self.ns_selector.is_visible() {
            let result = self.ns_selector.process_event(event);
            if let Some(view) = &mut self.view {
                view.handle_namespaces_selector_event(&result);
            }

            if result != ResponseEvent::NotHandled {
                return result;
            }
        }

        if self.res_selector.is_visible() {
            let result = self.res_selector.process_event(event);
            if let Some(view) = &mut self.view {
                view.handle_resources_selector_event(&result);
            }

            if result != ResponseEvent::NotHandled {
                return result;
            }
        }

        let result = if self.view.is_some() {
            self.process_view_event(event)
        } else {
            self.process_resources_event(event)
        };

        if result == ResponseEvent::NotHandled {
            if self.app_data.has_binding(event, KeyCommand::HistoryOpen) {
                self.footer.show_message_history();
                return ResponseEvent::Handled;
            }

            return self.footer.process_event(event);
        }

        result
    }

    fn process_view_event(&mut self, event: &TuiEvent) -> ResponseEvent {
        let resources = self.view.as_ref().map(|v| v.is_resources_selector_allowed());
        let namespaces = self.view.as_ref().map(|v| v.is_namespaces_selector_allowed());
        if self.process_selectors_event(event, resources.unwrap_or_default(), namespaces.unwrap_or_default()) {
            return ResponseEvent::Handled;
        }

        let Some(view) = &mut self.view else {
            return ResponseEvent::NotHandled;
        };

        let response = view.process_event(event);
        if response == ResponseEvent::Cancelled || response == ResponseEvent::ExitApplication {
            self.view = None;
            if response == ResponseEvent::Cancelled {
                self.resources.process_external_view_close();
                return ResponseEvent::Handled;
            }
        }

        response
    }

    fn process_resources_event(&mut self, event: &TuiEvent) -> ResponseEvent {
        let resources = self.resources.is_resources_selector_allowed();
        let namespaces = self.resources.is_namespaces_selector_allowed();
        if self.process_selectors_event(event, resources, namespaces) {
            return ResponseEvent::Handled;
        }

        self.resources.process_event(event)
    }

    fn process_selectors_event(
        &mut self,
        event: &TuiEvent,
        is_resources_selector_allowed: bool,
        is_namespaces_selector_allowed: bool,
    ) -> bool {
        if (!is_resources_selector_allowed && !is_namespaces_selector_allowed) || !self.app_data.borrow().is_connected() {
            self.ns_selector.hover(false);
            self.res_selector.hover(false);
            return false;
        }

        if matches!(event, TuiEvent::Mouse(mouse) if mouse.kind == MouseEventKind::Moved) {
            self.ns_selector.hover(
                event.is_in(MouseEventKind::Moved, self.areas[0])
                    && self.worker.borrow().namespaces.has_access()
                    && is_namespaces_selector_allowed,
            );
            self.res_selector
                .hover(event.is_in(MouseEventKind::Moved, self.areas[1]) && is_resources_selector_allowed);
        } else {
            self.ns_selector.hover(false);
            self.res_selector.hover(false);
        }

        if (self.app_data.has_binding(event, KeyCommand::SelectorLeft) || event.is_in(MouseEventKind::LeftClick, self.areas[0]))
            && self.worker.borrow().namespaces.has_access()
            && is_namespaces_selector_allowed
        {
            self.ns_selector
                .show_selected(self.app_data.borrow().current.namespace.as_str());
            return true;
        }

        if (self.app_data.has_binding(event, KeyCommand::SelectorRight) || event.is_in(MouseEventKind::LeftClick, self.areas[1]))
            && is_resources_selector_allowed
        {
            self.res_selector
                .show_selected_uid(self.resources.table.get_kind_for_selector().as_str());
            return true;
        }

        false
    }

    /// Allows all views to do some computations on every app tick.
    pub fn process_ticks(&mut self) -> ResponseEvent {
        if let Some(view_result) = self.view.as_mut().map(|view| view.process_tick()) {
            if view_result == ResponseEvent::Cancelled {
                self.view = None;
                return ResponseEvent::Handled;
            }

            view_result
        } else {
            self.resources.process_tick()
        }
    }

    /// Processes connection event.
    pub fn process_connection_event(&mut self, is_connected: bool) {
        if is_connected {
            self.footer().reset("100_disconnected");
        } else {
            let error_ch = self.app_data.borrow().config.symbols.error.ch;
            self.footer().set_icon("100_disconnected", Some(error_ch), IconKind::Error);
            self.ns_selector.hide();
            self.res_selector.hide();

            self.resources.process_disconnection();
            if let Some(view) = &mut self.view {
                view.process_disconnection();
            }
        }
    }

    /// Handles namespace change.
    pub fn handle_namespace_change(&mut self, namespace: Namespace) {
        self.resources.clear_header_scope(true);
        self.resources.set_namespace(namespace);
        if let Some(view) = &mut self.view {
            view.handle_namespace_change();
        }
    }

    /// Handles kind change.
    pub fn handle_kind_change(&mut self, to_select: ToSelectData) {
        self.resources.clear_header_scope(true);
        self.resources.set_next_highlight(to_select);
        if let Some(view) = &mut self.view {
            view.handle_kind_change();
        }
    }

    /// Adds current resource to the previous resources stack.
    pub fn remember_current_resource(&mut self) {
        self.resources.remember_current_resource();
    }

    /// Processes context change that app is connected to.
    pub fn process_context_change(&mut self, context: String, namespace: Namespace, version: String, scope: Scope) {
        if self.app_data.borrow().current.context != context {
            self.resources.process_disconnection();
            self.app_data.borrow_mut().is_pinned = false;
        }

        self.resources.set_resources_info(context, namespace, version, scope);
    }

    /// Resets all data for views.
    pub fn reset(&mut self) {
        self.resources.reset();
        self.ns_selector.select.items.clear();
        self.ns_selector.hide();
        self.res_selector.select.items.clear();
        self.res_selector.hide();
    }

    /// Caches and clears the resources list.
    pub fn cache_page_data(&mut self) {
        self.resources.cache_list_data();
    }

    /// Tries to restore list from the cache.
    pub fn restore_page_data(
        &mut self,
        kind: Option<&str>,
        namespace: Option<&str>,
        scope: &Scope,
        is_container: bool,
        filter: Option<&ResourceRefFilter>,
    ) {
        let key = {
            let data = &self.app_data.borrow().current;
            let kind = kind.unwrap_or_else(|| data.resource.kind.as_str());
            let ns = namespace.unwrap_or_else(|| data.namespace.as_str());
            build_cache_key(scope, kind, ns, is_container, filter)
        };

        self.resources.restore_list_data(&key);
    }

    /// Sets page view from resource scope.
    pub fn set_page_view(&mut self, scope: &Scope, is_all_namespaces: bool) {
        if *scope == Scope::Namespaced && is_all_namespaces {
            self.resources.set_view(ViewType::Full);
        } else {
            self.resources.set_view(ViewType::Compact);
        }
    }

    /// Forces scope for the resources header.
    pub fn force_header_scope(&mut self, scope: Option<Scope>) {
        self.resources.clear_header_scope(false);
        self.resources.table.header.set_scope(scope);
    }

    /// Shows delete resources dialog if anything is selected.
    pub fn ask_delete_resources(&mut self) {
        self.resources.ask_delete_resources();
    }

    /// Deletes resources that are currently selected on [`ResourcesView`].
    pub fn delete_resources(
        &mut self,
        propagation_policy: PropagationPolicy,
        terminate_immediately: bool,
        detach_finalizers: bool,
    ) {
        let resources = self.resources.table.list.table.get_selected_resources();
        let mut grouped: HashMap<&str, Vec<&ResourceItem>> = HashMap::new();
        for resource in resources {
            let namespace = resource.namespace.as_deref().unwrap_or_default();
            grouped.entry(namespace).or_default().push(resource);
        }

        for (namespace, resources) in grouped {
            let options = DeleteResourcesOptions {
                propagation_policy,
                terminate_immediately,
                detach_finalizers,
            };
            self.worker.borrow_mut().delete_resources(
                resources.iter().map(|r| (r.name.clone(), r.uid.clone())).collect(),
                namespace.into(),
                &self.resources.get_kind(),
                options,
            );
        }

        self.resources.deselect_all();
        self.footer
            .transmitter()
            .show_info("Selected resources marked for deletion", 3_000);
    }

    /// Sanitizes all suitable pods.
    pub fn sanitize_pods(&mut self) {
        let data = self.app_data.borrow();
        if !data.read_only && data.is_connected() && self.resources.table.is_pods() && self.resources.is_deletable() {
            let pods = self.resources.table.list.table.get_sanitizable_resources();

            let mut grouped: HashMap<&str, Vec<(String, String)>> = HashMap::new();
            for pod in pods {
                if let Some(namespace) = &pod.namespace {
                    grouped
                        .entry(namespace)
                        .or_default()
                        .push((pod.name.clone(), pod.uid.clone()));
                }
            }

            for (namespace, resources) in grouped {
                self.worker.borrow_mut().delete_resources(
                    resources,
                    namespace.into(),
                    &self.resources.get_kind(),
                    DeleteResourcesOptions {
                        propagation_policy: PropagationPolicy::default(),
                        terminate_immediately: false,
                        detach_finalizers: false,
                    },
                );
            }

            self.footer().show_info(
                "All succeeded and failed pods scheduled for deletion",
                DEFAULT_MESSAGE_DURATION,
            );
        }
    }

    /// Displays modal dialog for copying initial resources.
    pub fn show_missing_resources_dialog(&mut self) {
        self.resources.ask_copy_missing_resources();
    }

    /// Displays a list of available contexts to choose from.
    pub fn show_contexts_list(&mut self, list: &[NamedContext]) {
        self.resources.show_contexts_list(list);
    }

    /// Displays a list of available themes to choose from.
    pub fn show_themes_list(&mut self, list: Vec<std::path::PathBuf>) {
        self.resources.show_themes_list(list);
    }

    /// Displays a list of available symbols to choose from.
    pub fn show_symbols_list(&mut self) {
        self.resources.show_symbols_list();
    }

    /// Displays a list of known namespaces to choose from.
    pub fn show_namespaces_list(&mut self) {
        self.resources.show_namespaces_list(self.ns_selector.select.items.get_names());
    }

    /// Shows logs for the specified container or multiple containers if `containers` are provided.
    pub fn show_logs(&mut self, resource: ResourceRef, containers: Option<Vec<ResourceTag>>, previous: bool) {
        let worker = self.worker.borrow();
        let Some(client) = worker.kubernetes_client() else {
            return;
        };

        let containers = match containers {
            Some(containers) if !containers.is_empty() => containers
                .into_iter()
                .map(|container| {
                    ContainerRef::new(
                        resource.name.clone().unwrap_or_default(),
                        resource.namespace.clone(),
                        Some(container),
                    )
                })
                .collect(),
            _ => vec![ContainerRef::simple(
                resource.name.clone().unwrap_or_default(),
                resource.namespace.clone(),
                resource.container.clone(),
            )],
        };

        let view = LogsView::new(
            Rc::clone(&self.app_data),
            Rc::clone(&self.worker),
            client,
            LogsViewOptions {
                resource,
                containers,
                previous,
            },
            self.footer.get_transmitter(),
            self.workspace,
        );

        if let Ok(view) = view {
            self.view = Some(Box::new(view));
        }
    }

    /// Sends command to fetch resource's YAML to the background executor and opens empty YAML view.
    pub fn show_yaml(&mut self, command_id: Option<String>, resource: ResourceRef, is_new: bool, edit: bool) {
        let mut view = YamlView::new(
            Rc::clone(&self.app_data),
            Rc::clone(&self.worker),
            command_id,
            resource,
            self.footer.get_transmitter(),
            is_new,
            self.workspace,
        );
        if edit {
            view.switch_to_edit();
        }

        self.view = Some(Box::new(view));
    }

    /// Shows returned resource's template YAML in an already opened YAML view.
    pub fn new_yaml_result(&mut self, command_id: &str, result: Result<GetNewResourceYamlResult, GetNewResourceYamlError>) {
        self.handle_yaml_result(command_id, result, CommandResult::GetNewResourceYaml, "New YAML", true);
    }

    /// Shows returned resource's YAML in an already opened YAML view.
    pub fn show_yaml_result(&mut self, command_id: &str, result: Result<ResourceYamlResult, ResourceYamlError>) {
        self.handle_yaml_result(command_id, result, CommandResult::GetResourceYaml, "View YAML", true);
    }

    /// Process YAML patch result.
    pub fn create_yaml_result(&mut self, command_id: &str, result: Result<String, SetNewResourceYamlError>) {
        self.handle_yaml_result(command_id, result, CommandResult::SetNewResourceYaml, "Create YAML", false);
    }

    /// Process YAML patch result.
    pub fn edit_yaml_result(&mut self, command_id: &str, result: Result<String, SetResourceYamlError>) {
        self.handle_yaml_result(command_id, result, CommandResult::SetResourceYaml, "Patch YAML", false);
    }

    fn handle_yaml_result<R, E, F>(&mut self, command_id: &str, result: Result<R, E>, wrap: F, error_msg: &str, close: bool)
    where
        E: std::fmt::Display,
        F: FnOnce(Result<R, E>) -> CommandResult,
    {
        if self.view.as_ref().is_some_and(|v| !v.command_id_match(command_id)) {
            return;
        }

        if let Err(error) = result {
            let msg = format!("{error_msg} error: {error}");
            tracing::warn!("{}", msg);
            self.footer.transmitter().show_error(msg, DEFAULT_ERROR_DURATION);
            if close {
                self.view = None;
            }
        } else if let Some(view) = &mut self.view {
            view.process_command_result(wrap(result));
        }
    }

    /// Opens describe view for the specified resource.
    pub fn describe(&mut self, resource: ResourceRef) {
        if let Some(view) = DescribeView::new(
            &self.worker,
            Rc::clone(&self.app_data),
            resource,
            self.footer.get_transmitter(),
        ) {
            self.view = Some(Box::new(view));
        }
    }

    /// Opens shell / attach to the main process of the specified container.
    pub fn open_shell(&mut self, resource: ResourceRef, is_attach: bool) {
        if let Some(client) = self.worker.borrow().kubernetes_client().map(KubernetesClient::get_client) {
            self.footer().hide_hint();
            let mode = if is_attach { ShellMode::Attach } else { ShellMode::Shell };
            let view = ShellView::new(
                Rc::clone(&self.app_data),
                Rc::clone(&self.worker),
                client,
                resource.into(),
                mode,
                self.footer.get_transmitter(),
                self.workspace,
            );
            self.view = Some(Box::new(view));
        }
    }

    /// Creates a node shell pod and opens view that will run shell proces when pod will be ready.
    pub fn open_node_shell(&mut self, node: String) {
        if self.app_data.borrow().read_only {
            return;
        }

        let client = self.worker.borrow().kubernetes_client().map(KubernetesClient::get_client);
        let Some(client) = client else { return };
        let namespace = self.app_data.borrow().current.get_namespace();
        let namespace = if namespace.is_all() { "default".into() } else { namespace };
        let cancellation = tokio_util::sync::CancellationToken::new();
        let command_id = self.worker.borrow_mut().create_node_shell(
            node.clone(),
            namespace.clone(),
            self.app_data.borrow().config.node_image.clone(),
            cancellation.clone(),
        );

        if let Some(command_id) = command_id {
            self.footer().hide_hint();
            self.view = Some(Box::new(
                ShellView::new(
                    Rc::clone(&self.app_data),
                    Rc::clone(&self.worker),
                    client,
                    ContainerRef::from(ResourceRef::container(node, namespace, "shell".to_owned())),
                    ShellMode::Node,
                    self.footer.get_transmitter(),
                    self.workspace,
                )
                .wait_for_pod(command_id, cancellation),
            ));
        }
    }

    /// Cordons or uncordons specified node.
    pub fn cordon_node(&self, node: String, unschedulable: bool) {
        if !self.app_data.borrow().read_only {
            self.worker.borrow_mut().set_node_unschedulable(node, unschedulable);
        }
    }

    /// Drains specified node.
    pub fn drain_node(&self, node: String, options: DrainOptions) {
        if !self.app_data.borrow().read_only {
            self.worker.borrow_mut().drain_node(node, options);
        }
    }

    /// Rolls back a deployment to the selected replica set.
    pub fn rollback_deployment(&self, resource: ResourceRef) {
        if !self.app_data.borrow().read_only {
            self.worker.borrow_mut().rollback_deployment(resource);
        }
    }

    /// Sets a specified number of replicas for the selected deployment.
    pub fn scale_deployment(&self, resource: ResourceRef, replicas: i32) {
        if !self.app_data.borrow().read_only {
            self.worker.borrow_mut().scale_deployment(resource, replicas);
        }
    }

    /// Displays a list of available forward ports for a container to choose from.
    pub fn show_ports_list(&mut self, list: &[Port]) {
        self.resources.show_ports_list(list);
    }

    /// Shows port forwards view.
    pub fn show_port_forwards(&mut self) {
        let mut view = ForwardsView::new(
            Rc::clone(&self.app_data),
            Rc::clone(&self.worker),
            self.footer.get_transmitter(),
        );

        if self.app_data.borrow().is_pinned
            && let Some(filter) = self.app_data.borrow().pinned_filter.clone()
        {
            view.set_filter(filter);
        }

        self.view = Some(Box::new(view));
    }

    /// Runs plugin with the specified `id` and `context`.
    pub fn run_plugin(&mut self, id: &str, context: PluginContext) {
        let Some(plugin) = self.app_data.borrow().plugins.iter().find(|p| p.id == id).cloned() else {
            return;
        };

        if plugin.interactive {
            self.footer().hide_hint();

            let index = if context.resources.len() == 1 { Some(0) } else { None };
            let resolved_args = plugin.args.iter().map(|arg| context.resolve_arg(arg, index)).collect();
            let view = CmdView::new(
                self.worker.borrow().runtime_handle().clone(),
                Rc::clone(&self.app_data),
                plugin,
                resolved_args,
                self.footer.get_transmitter(),
                self.workspace,
            )
            .with_header_data(index.map(|i| &context.resources[i]));

            self.view = Some(Box::new(view));
        } else {
            let resource = context.resources.first().cloned().unwrap_or_default();
            let title = plugin.name.clone();
            let colors = self.app_data.borrow().theme.colors.syntax.yaml.clone();
            let keep_output = plugin.keep_output;
            let command_id = self.worker.borrow_mut().run_plugin(plugin, context, colors);
            if keep_output {
                let view = YamlView::new(
                    Rc::clone(&self.app_data),
                    Rc::clone(&self.worker),
                    command_id,
                    resource,
                    self.footer.get_transmitter(),
                    false,
                    self.workspace,
                );
                let icon = self.app_data.borrow().config.symbols.extension.ch;
                self.view = Some(Box::new(view.with_title(title, icon)));
            }
        }
    }

    /// Shows returned plugin command output in an already opened YAML view.
    pub fn show_plugin_output(&mut self, command_id: &str, result: Result<RunPluginOutput, RunPluginError>) {
        if self.view.as_ref().is_some_and(|v| !v.command_id_match(command_id)) {
            return;
        }
        if result.is_err() {
            self.view = None;
        } else if let Some(view) = &mut self.view {
            view.process_command_result(CommandResult::RunPluginOutput(result));
        }
    }

    /// Shows result from the ephemeral container injection in the footer.
    pub fn show_inject_result(&mut self, result: Result<ResourceRef, InjectContainerError>) {
        match result {
            Ok(resource) => {
                let msg = format!(
                    "Ephemeral container '{}' successfully injected into '{}' pod",
                    resource.container.as_deref().unwrap_or_default(),
                    resource.name.as_deref().unwrap_or_default()
                );
                tracing::info!("{}", msg);
                self.footer().show_info(msg, DEFAULT_MESSAGE_DURATION);
            },
            Err(error) => {
                let msg = format!("Ephemeral container error: {error}");
                tracing::warn!("{}", msg);
                self.footer().show_error(msg, DEFAULT_ERROR_DURATION);
            },
        }
    }

    /// Starts shell process for newly created node shell pod.
    pub fn show_node_shell_result(&mut self, command_id: &str, result: CommandResult) {
        if let Some(view) = &mut self.view
            && view.command_id_match(command_id)
        {
            view.process_command_result(result);
        }
    }

    /// Shows result from the file transfer in the footer.
    pub fn show_transfer_file_result(&mut self, result: Result<TransferFileResult, TransferFileError>) {
        match result {
            Ok(result) => {
                let msg = format!(
                    "{} '{}' successfully transferred {} the '{}' container, '{}' pod",
                    if result.is_directory { "Directory" } else { "File" },
                    result.file,
                    if result.is_download { "from" } else { "to" },
                    result.container,
                    result.pod,
                );
                tracing::info!("{}", msg);
                self.footer().show_info(msg, DEFAULT_MESSAGE_DURATION);
            },
            Err(error) => {
                let msg = format!("File transfer error: {error}");
                tracing::warn!("{}", msg);
                self.footer().show_error(msg, DEFAULT_ERROR_DURATION);
            },
        }
    }

    /// Updates footer message history pane hint with current key binding.
    pub fn set_message_history_hint(&mut self) {
        let copy_key = self.app_data.get_key_name(KeyCommand::ContentCopy).to_ascii_uppercase();
        let icon = self.app_data.borrow().config.symbols.hint.right;
        let hint = format!("{icon}Select message, then press ␝{copy_key}␝ to copy to clipboard  ");
        self.footer.set_message_history_hint(hint);
    }

    /// Updates the read-only icon in the footer based on the current application data.
    pub fn update_read_only_footer_icon(&self) {
        update_read_only_icon(self.footer(), &self.app_data.borrow());
    }

    fn copy_footer_message(&self) {
        if let Some(message) = self.footer.get_highlighted_history_message() {
            if let Some(clipboard) = &mut self.app_data.borrow_mut().clipboard
                && clipboard.borrow_mut().set_text(message).is_ok()
            {
                self.footer.transmitter().show_info("Message copied to clipboard", 3_000);
            } else {
                self.footer
                    .transmitter()
                    .show_error("Unable to access clipboard functionality", 5_000);
            }
        }
    }
}

fn set_command_palette_hint(footer_tx: &NotificationSink, app_data: &SharedAppData) {
    let command_palette_key = app_data.get_key_name(KeyCommand::CommandPaletteOpen).to_ascii_uppercase();
    let icon = app_data.borrow().config.symbols.hint.right;
    footer_tx.show_hint(format!("{icon}Press ␝{command_palette_key}␝ to open command palette"));
}
