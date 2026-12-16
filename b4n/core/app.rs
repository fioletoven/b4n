use anyhow::Result;
use b4n_common::{DEFAULT_ERROR_DURATION, DEFAULT_MESSAGE_DURATION, IconKind};
use b4n_config::keys::{KeyBindings, KeyCommand};
use b4n_config::symbols::Symbols;
use b4n_config::themes::Theme;
use b4n_config::{Config, ConfigError, ConfigWatcher, History, PluginsWatcher, SyntaxData};
use b4n_kube::client::ClientOptions;
use b4n_kube::{Kind, NAMESPACES, Namespace, ResourceRef};
use b4n_tasks::commands::{
    Command, CommandResult, InstallationError, InstallationResult, KubernetesClientError, KubernetesClientInfo,
    KubernetesClientResult, ListKubeContextsCommand, ListThemesCommand,
};
use b4n_tui::widgets::Footer;
use b4n_tui::{ResponseEvent, ScopeData, ToSelectData, Tui, TuiEvent};
use kube::discovery::Scope;
use std::cell::RefCell;
use std::net::{IpAddr, SocketAddr};
use std::rc::Rc;
use std::time::{Duration, Instant};
use tokio::runtime::Handle;

use crate::core::managers::{KubernetesClientManager, ViewsManager};
use crate::core::{AppData, BgWorker, BgWorkerError, SharedAppData, SharedAppDataExt, SharedBgWorker};
use crate::ui::views::ResourcesView;

/// Application execution flow.
#[derive(Clone, Debug, PartialEq)]
pub enum ExecutionFlow {
    Continue,
    Stop,
}

#[derive(Clone, Copy, PartialEq)]
enum TrackFlow {
    Nothing,
    Add,
    Clear,
}

/// Main application object that orchestrates terminal, UI widgets and background workers.
pub struct App {
    data: SharedAppData,
    tui: Tui,
    worker: SharedBgWorker,
    config_watcher: ConfigWatcher<Config>,
    history_watcher: ConfigWatcher<History>,
    theme_watcher: ConfigWatcher<Theme>,
    plugins_watcher: PluginsWatcher,
    client_manager: KubernetesClientManager,
    views_manager: ViewsManager,
}

impl App {
    /// Creates new [`App`] instance.
    pub fn new(runtime: Handle, data: AppData, options: ClientOptions) -> Result<Self> {
        let is_mouse_enabled = data.config.mouse;
        let theme_path = data.config.theme_path();
        let syntax_data = SyntaxData::new(&data.theme);
        let data = Rc::new(RefCell::new(data));
        let footer = Footer::default();
        let worker = Rc::new(RefCell::new(BgWorker::new(
            runtime.clone(),
            footer.get_transmitter(),
            syntax_data,
        )));
        let resources = ResourcesView::new(Rc::clone(&data), Rc::clone(&worker), footer.get_transmitter());
        let client_manager =
            KubernetesClientManager::new(Rc::clone(&data), Rc::clone(&worker), footer.get_transmitter(), options);
        let mut views_manager = ViewsManager::new(Rc::clone(&data), Rc::clone(&worker), resources, footer);
        views_manager.set_message_history_hint();

        Ok(Self {
            data,
            tui: Tui::new(is_mouse_enabled)?,
            worker,
            config_watcher: Config::watcher(runtime.clone()),
            history_watcher: History::watcher(runtime.clone()),
            theme_watcher: ConfigWatcher::new(runtime.clone(), theme_path),
            plugins_watcher: PluginsWatcher::new(runtime, Config::plugins_dir()),
            client_manager,
            views_manager,
        })
    }

    /// Starts app with initial data.
    pub fn start(&mut self, context: String, kind: Kind, namespace: Namespace, read_only: Option<bool>) -> Result<()> {
        self.client_manager
            .request_new_client(context.clone(), kind, namespace.clone());
        self.views_manager
            .process_context_change(context, namespace, String::default(), Scope::Cluster);
        self.data.borrow_mut().update_read_only_for_context(read_only);
        self.views_manager.update_read_only_footer_icon();
        self.config_watcher.start()?;
        self.history_watcher.start()?;
        self.theme_watcher.start()?;
        self.plugins_watcher.start()?;
        self.tui.enter_terminal()?;
        self.update_mouse_state();

        Ok(())
    }

    /// Cancels all app tasks.
    pub fn cancel(&mut self) {
        self.worker.borrow_mut().cancel_all();
        self.config_watcher.cancel();
        self.history_watcher.cancel();
        self.theme_watcher.cancel();
        self.plugins_watcher.cancel();
        self.tui.cancel();
    }

    /// Stops app.
    pub fn stop(&mut self) -> Result<()> {
        self.worker.borrow_mut().stop_all();
        self.config_watcher.stop();
        self.history_watcher.stop();
        self.theme_watcher.stop();
        self.plugins_watcher.stop();
        self.tui.exit_terminal()?;

        Ok(())
    }

    /// Starts the shared budget for optional work during this frame.
    pub fn begin_frame(&mut self, start: Instant, work_budget: Duration) {
        self.data.borrow_mut().begin_frame(start, work_budget);
    }

    /// Checks if `themes` and `plugins` directories exist.
    pub fn check_resources_dir(&mut self) {
        if !self.data.borrow().history.ignore_missing_resources
            && Config::are_resource_dirs_missing()
            && Config::are_bundled_resources_available()
        {
            self.views_manager.show_missing_resources_dialog();
        }
    }

    /// Shows error in the app footer.
    pub fn show_error(&self, error: String) {
        self.views_manager.footer().show_error(error, DEFAULT_ERROR_DURATION);
    }

    /// Shows theme error in the app footer.
    pub fn show_theme_error(&self, error: String) {
        let icon = Some(self.data.borrow().config.symbols.theme.ch);
        self.views_manager.footer().show_error(error, DEFAULT_ERROR_DURATION);
        self.views_manager.footer().set_icon("000_notheme", icon, IconKind::Error);
    }

    /// Process all waiting events.
    pub fn process_events(&mut self) -> Result<ExecutionFlow> {
        if let Some(Ok(config)) = self.config_watcher.try_next() {
            self.theme_watcher.change_file(config.theme_path())?;

            {
                let mut data = self.data.borrow_mut();
                data.key_bindings = KeyBindings::default_with(config.key_bindings.clone());
                data.config = config;
            }

            self.views_manager.set_message_history_hint();
        }

        if let Some(Ok(history)) = self.history_watcher.try_next() {
            self.data.borrow_mut().history = history;
        }

        match self.theme_watcher.try_next() {
            Some(Ok(theme)) => {
                self.worker.borrow_mut().update_syntax_data(SyntaxData::new(&theme));
                self.data.borrow_mut().theme = theme;
                self.views_manager.footer().set_icon("000_notheme", None, IconKind::Error);
            },
            Some(Err(error))
                if !self.data.borrow().config.is_default_theme() || matches!(error, ConfigError::DeserializationError(_)) =>
            {
                let theme = &self.data.borrow().config.theme;
                self.show_theme_error(format!("Error loading '{theme}' theme: {error}"));
            },
            _ => (),
        }

        match self.plugins_watcher.try_next() {
            Some(Ok(plugins)) => self.data.borrow_mut().plugins = plugins,
            Some(Err(error)) => self.show_error(format!("Error loading plugins: {error}")),
            _ => (),
        }

        while self.data.has_frame_budget()
            && let Ok(event) = self.tui.event_rx.try_recv()
        {
            match self.process_event(&event) {
                Ok(response) => {
                    if response == ResponseEvent::ExitApplication {
                        return Ok(ExecutionFlow::Stop);
                    }
                },
                Err(error) => self.show_error(error.to_string()),
            }
        }

        self.process_commands_results();
        self.process_connection_events();

        self.views_manager.update_lists();
        if self.views_manager.process_ticks() == ResponseEvent::ExitApplication {
            return Ok(ExecutionFlow::Stop);
        }

        Ok(ExecutionFlow::Continue)
    }

    /// Draws UI page on a terminal frame.
    pub fn draw_frame(&mut self) -> Result<()> {
        self.tui.terminal.draw(|frame| {
            self.views_manager.draw(frame);
        })?;

        Ok(())
    }

    /// Processes single TUI event.
    fn process_event(&mut self, event: &TuiEvent) -> Result<ResponseEvent> {
        if self.data.has_binding(event, KeyCommand::ApplicationExit) {
            return Ok(ResponseEvent::ExitApplication);
        }

        if self.data.has_binding(event, KeyCommand::MouseSupportToggle) {
            let _ = self.tui.toggle_mouse_support();
            self.update_mouse_state();
            return Ok(ResponseEvent::Handled);
        }

        match self.views_manager.process_event(event) {
            ResponseEvent::ExitApplication => return Ok(ResponseEvent::ExitApplication),
            ResponseEvent::Change(kind, namespace) => {
                self.change(kind.into(), namespace.into(), ToSelectData::None, TrackFlow::Clear)?;
            },
            ResponseEvent::ChangeAndSelect(kind, namespace, to_select) => {
                self.change(kind.into(), namespace.into(), to_select, TrackFlow::Clear)?;
            },
            ResponseEvent::ChangeAndSelectPrev(kind, namespace, to_select) => {
                self.change(kind.into(), namespace.into(), to_select, TrackFlow::Nothing)?;
            },
            ResponseEvent::ChangeKind(kind) => self.change_kind(kind.into(), ToSelectData::None)?,
            ResponseEvent::ChangeKindAndSelect(kind, to_select) => self.change_kind(kind.into(), to_select)?,
            ResponseEvent::ChangeNamespace(namespace) => self.change_namespace(namespace.into())?,
            ResponseEvent::ViewContainers(pod_name, pod_namespace) => self.view_containers(pod_name, pod_namespace.into())?,
            ResponseEvent::ViewInvolved(kind, namespace, to_select) => {
                self.view_involved(kind.into(), namespace.into(), to_select)?;
            },
            ResponseEvent::ViewScoped(kind, namespace, to_select, scope) => {
                self.view_scoped(kind.into(), namespace.into(), to_select, scope, TrackFlow::Add)?;
            },
            ResponseEvent::ViewScopedPrev(kind, namespace, to_select, scope) => {
                self.view_scoped(kind.into(), namespace.into(), to_select, scope, TrackFlow::Nothing)?;
            },
            ResponseEvent::ViewNamespaces => self.view_namespaces()?,
            ResponseEvent::ListKubeContexts => self.list_kube_contexts(),
            ResponseEvent::ListThemes => self.list_app_themes(),
            ResponseEvent::ListSymbols => self.views_manager.show_symbols_list(),
            ResponseEvent::ListNamespaces => self.views_manager.show_namespaces_list(),
            ResponseEvent::ListResourcePorts(resource) => self.worker.borrow_mut().list_resource_ports(resource),
            ResponseEvent::ChangeContext(context, namespace) => self.request_kubernetes_client(context, namespace.as_deref()),
            ResponseEvent::ChangeTheme(theme) => self.process_theme_change(theme),
            ResponseEvent::ChangeSymbols(symbols) => self.process_symbols_change(symbols),
            ResponseEvent::AskDeleteResources => self.views_manager.ask_delete_resources(),
            ResponseEvent::DeleteResources(policy, force, detach) => self.views_manager.delete_resources(policy, force, detach),
            ResponseEvent::SanitizePods => self.views_manager.sanitize_pods(),
            ResponseEvent::NewYaml(resource, is_full) => self.request_yaml_template(resource, is_full),
            ResponseEvent::ViewYaml(resource, decode, edit) => self.request_yaml(resource, decode, edit),
            ResponseEvent::ViewLogs(resource, containers) => self.views_manager.show_logs(resource, containers, false),
            ResponseEvent::ViewPreviousLogs(resource, containers) => self.views_manager.show_logs(resource, containers, true),
            ResponseEvent::Describe(resource) => self.views_manager.describe(resource),
            ResponseEvent::AttachContainer(container) => self.views_manager.open_shell(container, true),
            ResponseEvent::OpenShell(container) => self.views_manager.open_shell(container, false),
            ResponseEvent::OpenNodeShell(node) => self.views_manager.open_node_shell(node),
            ResponseEvent::CordonNode(node, cordon) => self.views_manager.cordon_node(node, cordon),
            ResponseEvent::DrainNode(node, options) => self.views_manager.drain_node(node, options),
            ResponseEvent::RollbackDeployment(resource) => self.views_manager.rollback_deployment(resource),
            ResponseEvent::ScaleDeployment(resource, replicas) => self.views_manager.scale_deployment(resource, replicas),
            ResponseEvent::ShowPortForwards => self.views_manager.show_port_forwards(),
            ResponseEvent::PortForward(resource, to, from, address) => self.port_forward(resource, to, from, &address),
            ResponseEvent::RunPlugin(id, context) => self.views_manager.run_plugin(&id, context),
            ResponseEvent::InjectContainer(resource, container) => {
                self.worker.borrow_mut().inject_container(&resource, container);
            },
            ResponseEvent::TransferFile(container, context) => {
                self.worker
                    .borrow_mut()
                    .transfer_file(container, context, &self.data.borrow().config.symbols);
            },
            _ => (),
        }

        Ok(ResponseEvent::Handled)
    }

    /// Processes results from commands execution.
    fn process_commands_results(&mut self) {
        while self.data.has_frame_budget()
            && let Some(command) = { self.worker.borrow_mut().check_command_result() }
        {
            match command.result {
                CommandResult::InstallMissingResources(result) => self.process_assets_installation_result(result),
                CommandResult::KubernetesClient(result) => self.change_client(&command.id, result),
                CommandResult::GetNewResourceYaml(result) => self.views_manager.new_yaml_result(&command.id, result),
                CommandResult::GetResourceYaml(result) => self.views_manager.show_yaml_result(&command.id, result),
                CommandResult::SetNewResourceYaml(result) => self.views_manager.create_yaml_result(&command.id, result),
                CommandResult::SetResourceYaml(result) => self.views_manager.edit_yaml_result(&command.id, result),
                CommandResult::ContextsList(list) => self.views_manager.show_contexts_list(&list),
                CommandResult::ThemesList(list) => self.views_manager.show_themes_list(list),
                CommandResult::ResourcePortsList(list) => self.views_manager.show_ports_list(&list),
                CommandResult::RunPluginOutput(result) => self.views_manager.show_plugin_output(&command.id, result),
                CommandResult::InjectedContainer(result) => self.views_manager.show_inject_result(result),
                CommandResult::CreatedNodeShell(result) => {
                    self.views_manager
                        .show_node_shell_result(&command.id, CommandResult::CreatedNodeShell(result));
                },
                CommandResult::TransferFile(result) => self.views_manager.show_transfer_file_result(result),
            }
        }
    }

    /// Processes connection events.
    fn process_connection_events(&mut self) {
        self.data.borrow_mut().state = self.worker.borrow().get_connection_state();
        self.client_manager.process_request_overdue();
        if let Some(is_connected) = self.client_manager.get_connection_state_if_changed() {
            self.views_manager.process_connection_event(*is_connected);
        }
    }

    /// Changes observed resources namespace and kind, optionally selects one of the new kinds.
    fn change(
        &mut self,
        kind: Kind,
        namespace: Namespace,
        to_select: ToSelectData,
        track: TrackFlow,
    ) -> Result<(), BgWorkerError> {
        let kind = self.worker.borrow().ensure_kind_is_plural(kind);
        if !self.data.borrow().current.is_namespace_equal(&namespace)
            || !self.data.borrow().current.is_kind_equal(&kind)
            || self.data.borrow().current.resource.filter.is_some()
        {
            if track == TrackFlow::Add {
                self.views_manager.remember_current_resource();
            } else if track == TrackFlow::Clear {
                self.data.borrow_mut().previous.clear();
            }

            self.views_manager.handle_kind_change(to_select);
            self.views_manager.handle_namespace_change(namespace.clone());
            let resource = ResourceRef::new(kind.clone(), namespace.clone());
            let scope = self.worker.borrow_mut().restart(resource)?;
            self.process_resources_change(Some(kind.into()), Some(namespace.into()), &scope);
        }

        Ok(())
    }

    /// Changes observed resources kind, optionally selects one of them.\
    /// **Note** that it selects current namespace if the resource kind is `namespaces`.
    fn change_kind(&mut self, kind: Kind, to_select: ToSelectData) -> Result<(), BgWorkerError> {
        let kind = self.worker.borrow().ensure_kind_is_plural(kind);
        if (!self.data.borrow().current.is_kind_equal(&kind) || self.data.borrow().current.resource.filter.is_some())
            && (!kind.is_namespaces() || self.worker.borrow().namespaces.has_access())
        {
            let namespace = self.data.borrow().current.get_namespace();
            if kind.as_str() == NAMESPACES {
                let to_select = ToSelectData::Some(namespace.as_str().to_owned(), String::new());
                self.views_manager.handle_kind_change(to_select);
            } else {
                self.views_manager.handle_kind_change(to_select);
            }
            let scope = self.worker.borrow_mut().restart_new_kind(kind.clone(), namespace)?;
            self.process_resources_change(Some(kind.into()), None, &scope);
            self.data.borrow_mut().previous.clear();
        }

        Ok(())
    }

    /// Changes namespace for observed resources.
    fn change_namespace(&mut self, namespace: Namespace) -> Result<(), BgWorkerError> {
        if !self.data.borrow().current.is_namespace_equal(&namespace) {
            if self.data.borrow().is_constrained() && !self.data.borrow().current.resource.kind.is_namespaces() {
                let previous = self
                    .data
                    .borrow()
                    .previous
                    .last()
                    .map(|p| (p.resource.kind.clone(), p.highlighted.clone()));
                if let Some((kind, name)) = previous {
                    self.change(kind, namespace, name, TrackFlow::Clear)?;
                }
            } else {
                self.update_history_data(None, Some(namespace.clone().into()));
                self.views_manager.handle_namespace_change(namespace.clone());
                if self.data.borrow().current.scope == Scope::Namespaced {
                    self.views_manager.cache_page_data();
                    self.views_manager
                        .restore_page_data(None, Some(namespace.as_str()), &Scope::Namespaced, false, None);
                    self.worker.borrow_mut().restart_new_namespace(namespace)?;
                }
            }
        }

        Ok(())
    }

    /// Changes observed resources to `containers` for a specified `pod`.
    fn view_containers(&mut self, pod_name: String, pod_namespace: Namespace) -> Result<(), BgWorkerError> {
        self.views_manager.remember_current_resource();
        self.views_manager.cache_page_data();
        self.views_manager
            .restore_page_data(Some(&pod_name), Some(pod_namespace.as_str()), &Scope::Namespaced, true, None);
        self.views_manager.set_page_view(&Scope::Cluster, pod_namespace.is_all());
        self.views_manager.force_header_scope(Some(Scope::Namespaced));
        self.worker.borrow_mut().restart_containers(pod_name, pod_namespace)?;

        Ok(())
    }

    /// Changes observed resource to the involved object.
    fn view_involved(&mut self, kind: Kind, namespace: Namespace, to_select: ToSelectData) -> Result<(), BgWorkerError> {
        let kind = self.worker.borrow().ensure_kind_is_plural(kind);
        if let ToSelectData::Some(name, _) = &to_select {
            let mut scope = ScopeData::scope(self.data.borrow().current.scope.clone());
            scope.filter.name = Some(name.clone());
            scope.filter.fields = Some(format!("metadata.name={name}"));
            return self.view_scoped(kind, namespace, to_select, scope, TrackFlow::Add);
        }

        self.change(kind, namespace, to_select, TrackFlow::Add)
    }

    /// Changes observed resource to the scoped one.
    fn view_scoped(
        &mut self,
        kind: Kind,
        namespace: Namespace,
        to_select: ToSelectData,
        scope: ScopeData,
        track: TrackFlow,
    ) -> Result<(), BgWorkerError> {
        let is_namespace_equal = self.data.borrow().current.resource.namespace == namespace;
        if !self.data.borrow().current.is_kind_equal(&kind)
            || !is_namespace_equal
            || self.data.borrow().current.resource.filter.as_ref() != Some(&scope.filter)
        {
            if track == TrackFlow::Add {
                self.views_manager.remember_current_resource();
            }

            let is_all_namespaces = namespace.is_all();
            self.views_manager.handle_kind_change(to_select);
            if !is_namespace_equal {
                self.views_manager.handle_namespace_change(namespace.clone());
            }
            self.views_manager.cache_page_data();
            self.views_manager.restore_page_data(
                Some(kind.as_str()),
                Some(namespace.as_str()),
                &scope.list,
                false,
                Some(&scope.filter),
            );
            self.views_manager.set_page_view(&scope.list, is_all_namespaces);
            self.views_manager.force_header_scope(Some(scope.header));

            let resource = ResourceRef::filtered(kind, namespace, scope.filter);
            self.worker.borrow_mut().restart(resource)?;
        }

        Ok(())
    }

    /// Changes observed resources kind to `namespaces`.
    fn view_namespaces(&mut self) -> Result<(), BgWorkerError> {
        self.change_kind(NAMESPACES.into(), ToSelectData::None)
    }

    /// Runs command to list kube contexts from the current config.
    fn list_kube_contexts(&mut self) {
        let kubeconfig_path = self.data.borrow().history.kubeconfig_path().map(String::from);
        self.worker
            .borrow_mut()
            .run_command(Command::ListKubeContexts(ListKubeContextsCommand { kubeconfig_path }));
    }

    /// Runs command to list themes from the themes directory.
    fn list_app_themes(&self) {
        self.worker.borrow_mut().run_command(Command::ListThemes(ListThemesCommand));
    }

    /// Changes kubernetes client to the new one.
    fn change_client(&mut self, command_id: &str, result: Result<KubernetesClientResult, KubernetesClientError>) {
        if let Some(result) = self.client_manager.process_result(command_id, result) {
            let context = result.client.context().to_owned();
            let version = result.client.k8s_version().to_owned();
            let resource = ResourceRef::new(result.kind.clone(), result.namespace.clone());

            let scope = self.worker.borrow_mut().start(result.client, result.discovery, resource);
            self.data.borrow_mut().client_info = result.client_info;
            if let Ok(scope) = scope {
                self.views_manager
                    .process_context_change(context, result.namespace.clone(), version, scope.clone());
                self.process_resources_change(Some(result.kind.into()), Some(result.namespace.into()), &scope);
            }
        }
    }

    /// Performs all necessary actions needed when resources view changes.\
    /// **Note** that this means the resource list will change soon.
    fn process_resources_change(&mut self, kind: Option<String>, namespace: Option<String>, scope: &Scope) {
        let is_all_namespaces = namespace
            .as_deref()
            .map_or_else(|| self.data.borrow().current.get_namespace(), Namespace::from)
            .is_all();
        self.views_manager.cache_page_data();
        self.views_manager
            .restore_page_data(kind.as_deref(), namespace.as_deref(), scope, false, None);
        self.update_history_data(kind, namespace);
        self.views_manager.set_page_view(scope, is_all_namespaces);
    }

    /// Changes application theme.
    fn process_theme_change(&mut self, theme: String) {
        if self.apply_theme(theme) {
            self.config_watcher.skip_next();
            self.worker.borrow_mut().save_config(self.data.borrow().config.clone());
            let msg = format!("Theme changed to '{}'", self.data.borrow().config.theme);
            self.views_manager.footer().show_info(msg, DEFAULT_MESSAGE_DURATION);
        }
    }

    /// Changes application symbols configuration.
    fn process_symbols_change(&mut self, symbols: Symbols) {
        if self.apply_symbols(symbols) {
            self.config_watcher.skip_next();
            self.worker.borrow_mut().save_config(self.data.borrow().config.clone());
            let msg = format!("Symbols changed to '{}'", self.data.borrow().config.symbols.as_str());
            self.views_manager.footer().show_info(msg, DEFAULT_MESSAGE_DURATION);
        }
    }

    /// Changes application symbols and theme configuration.
    fn process_symbols_and_theme_change(&mut self, symbols: Symbols, theme: String) {
        let symbols_changed = self.apply_symbols(symbols);
        let theme_changed = self.apply_theme(theme);

        if symbols_changed || theme_changed {
            self.config_watcher.skip_next();
            self.worker.borrow_mut().save_config(self.data.borrow().config.clone());
            if symbols_changed {
                let msg = format!("Symbols changed to '{}'", self.data.borrow().config.symbols.as_str());
                self.views_manager.footer().show_info(msg, DEFAULT_MESSAGE_DURATION);
            }
            if theme_changed {
                let msg = format!("Theme changed to '{}'", self.data.borrow().config.theme);
                self.views_manager.footer().show_info(msg, DEFAULT_MESSAGE_DURATION);
            }
        }
    }

    fn apply_theme(&mut self, theme: String) -> bool {
        if self.data.borrow().config.theme != theme {
            self.data.borrow_mut().config.theme = theme;
            let theme_path = self.data.borrow().config.theme_path();
            let _ = self.theme_watcher.change_file(theme_path);
            return true;
        }

        false
    }

    fn apply_symbols(&mut self, symbols: Symbols) -> bool {
        if self.data.borrow().config.symbols != symbols {
            self.data.borrow_mut().config.symbols = symbols;
            self.views_manager.set_message_history_hint();
            self.views_manager.update_read_only_footer_icon();
            self.update_mouse_state();
            return true;
        }

        false
    }

    /// Performs all necessary actions after copying missing resources from the bundled assets.
    pub fn process_assets_installation_result(&mut self, result: Result<InstallationResult, InstallationError>) {
        match result {
            Ok(result) => {
                self.views_manager
                    .footer()
                    .show_info("Bundled assets copied successfully", DEFAULT_MESSAGE_DURATION);
                if let Some(theme) = result.theme {
                    self.process_symbols_and_theme_change(result.symbols, theme);
                } else {
                    self.process_symbols_change(result.symbols);
                }
            },
            Err(error) => self
                .views_manager
                .footer()
                .show_error(error.to_string(), DEFAULT_ERROR_DURATION),
        }
    }

    /// Updates `kind` and `namespace` in the app history data and saves it to a file.
    fn update_history_data(&mut self, kind: Option<String>, namespace: Option<String>) {
        let context = { self.data.borrow().current.context.clone() };
        self.data
            .borrow_mut()
            .history
            .create_or_update_context(context, kind, namespace);

        self.history_watcher.skip_next();
        self.worker.borrow_mut().save_history(self.data.borrow().history.clone());
    }

    /// Requests new kubernetes client with configured kind and namespace.
    fn request_kubernetes_client(&mut self, context: String, namespace: Option<&str>) {
        // if we are disconnected allow to reload the same context in case it changed
        if self.data.borrow().current.context == context && self.data.borrow().is_connected() {
            return;
        }

        self.client_manager.erase_request(true);
        self.data.borrow_mut().client_info = KubernetesClientInfo::default();
        self.worker.borrow_mut().stop();

        let (kind, namespace) = self.data.borrow().get_namespaced_resource_from_config(&context, namespace);
        self.views_manager.reset();
        self.views_manager
            .process_context_change(context.clone(), namespace.clone(), String::default(), Scope::Cluster);
        self.data.borrow_mut().update_read_only_for_context(None);
        self.views_manager.update_read_only_footer_icon();

        self.client_manager.request_new_client(context, kind, namespace);
    }

    /// Sends command to fetch resource's YAML template to the background executor.
    fn request_yaml_template(&mut self, resource: ResourceRef, is_full: bool) {
        let command_id = self.worker.borrow_mut().get_yaml_template(
            resource.name.clone(),
            resource.namespace.clone(),
            resource.kind.clone(),
            is_full,
        );

        self.views_manager.show_yaml(command_id, resource, true, true);
    }

    /// Sends command to fetch resource's YAML to the background executor.
    fn request_yaml(&mut self, resource: ResourceRef, decode: bool, edit: bool) {
        let command_id = self.worker.borrow_mut().get_yaml(
            resource.name.clone().unwrap_or_default(),
            resource.namespace.clone(),
            resource.kind.clone(),
            decode,
        );

        self.views_manager.show_yaml(command_id, resource, false, edit);
    }

    /// Creates port forward task for the specified resource.
    fn port_forward(&mut self, resource: ResourceRef, container_port: u16, local_port: u16, local_address: &str) {
        if let Ok(ip_addr) = local_address.parse::<IpAddr>() {
            let address = SocketAddr::from((ip_addr, local_port));
            self.worker.borrow_mut().start_port_forward(resource, container_port, address);
        }
    }

    fn update_mouse_state(&self) {
        let icon = if self.tui.is_mouse_enabled() {
            Some(self.data.borrow().config.symbols.mouse.ch)
        } else {
            None
        };
        self.views_manager.footer().set_icon("050_mouse", icon, IconKind::Default);
        self.data.borrow_mut().is_mouse_enabled = self.tui.is_mouse_enabled();
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
