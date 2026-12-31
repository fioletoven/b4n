use b4n_common::calculate_hash;
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::fs::{self, File};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::runtime::Handle;

use crate::{Config, ConfigError, ConfigWatcher, Persistable};

/// Keeps context configuration.
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct ContextInfo {
    pub name: String,
    pub namespace: String,
    pub kind: String,
    pub filter_history: Vec<HistoryItem>,
    pub search_history: Vec<HistoryItem>,
    pub namespace_history: Vec<HistoryItem>,
}

impl ContextInfo {
    /// Creates new [`ContextInfo`] instance.
    pub fn new(name: String) -> Self {
        Self {
            name,
            ..Default::default()
        }
    }

    /// Optionally updates `kind` and / or `namespace`.
    pub fn update(&mut self, kind: Option<String>, namespace: Option<String>) {
        if let Some(namespace) = namespace {
            self.namespace = namespace;
        }

        if let Some(kind) = kind {
            self.kind = kind;
        }
    }
}

/// Keeps context configuration for individual kubeconfig.
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct KubeConfig {
    pub current_context: Option<String>,
    pub contexts: Vec<ContextInfo>,
}

impl KubeConfig {
    /// Creates new [`KubeConfig`] instance.
    pub fn new(context: String, kind: Option<String>, namespace: Option<String>) -> Self {
        let mut new_context = ContextInfo::new(context.clone());
        new_context.update(kind, namespace);

        Self {
            current_context: Some(context),
            contexts: vec![new_context],
        }
    }
}

/// Application history.
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct History {
    pub ignore_missing_resources: bool,
    pub kubeconfigs: HashMap<String, KubeConfig>,
    #[serde(skip)]
    current_kubeconfig: Option<String>,
    #[serde(skip)]
    current_hash: Option<String>,
}

impl History {
    /// Returns watcher for history.
    pub fn watcher(runtime: Handle) -> ConfigWatcher<History> {
        ConfigWatcher::new(runtime, History::default_path())
    }

    /// Loads history from a file or creates default one if the file does not exist.
    pub async fn load_or_create() -> Result<Self, ConfigError> {
        let history = Self::load(&History::default_path()).await;
        match history {
            Ok(history) => Ok(history),
            Err(ConfigError::SerializationError(_)) => Ok(Self::default()),
            Err(_) => {
                let history = Self::default();
                history.save(&History::default_path()).await?;
                Ok(history)
            },
        }
    }

    /// Returns a kind stored in the history under a specific context name.
    pub fn get_kind(&self, context: &str) -> Option<&str> {
        self.context(context).map(|c| c.kind.as_str())
    }

    /// Returns a namespace stored in the history under a specific context name.
    pub fn get_namespace(&self, context: &str) -> Option<&str> {
        self.context(context).map(|c| c.namespace.as_str())
    }

    /// Gets the currently used kubeconfig path.
    pub fn kubeconfig_path(&self) -> Option<&str> {
        self.current_kubeconfig.as_deref()
    }

    /// Sets the currently used kubeconfig path.
    pub fn set_kubeconfig_path(&mut self, path: Option<String>) {
        self.current_hash = path.as_ref().map(|p| calculate_hash(p, 8));
        self.current_kubeconfig = path;
    }

    /// Returns currently selected context name.
    pub fn current_context(&self) -> Option<&str> {
        self.current_config()?.current_context.as_deref()
    }

    /// Creates or updates (if exists) context data.
    pub fn create_or_update_context(&mut self, context: String, kind: Option<String>, namespace: Option<String>) {
        if let Some(config) = self.current_config_mut() {
            if let Some(index) = config.contexts.iter().position(|c| c.name == context) {
                config.contexts[index].update(kind, namespace);
            } else {
                let mut context = ContextInfo::new(context.clone());
                context.update(kind, namespace);
                config.contexts.push(context);
            }

            config.current_context = Some(context);
        } else {
            self.kubeconfigs
                .insert(self.config_key().to_owned(), KubeConfig::new(context, kind, namespace));
        }
    }

    /// Gets `filter_history` from the specified `context` of the current kubeconfig.
    pub fn filter_history(&self, context: &str) -> &[HistoryItem] {
        self.get_history(context, |c| &c.filter_history)
    }

    /// Puts item to `filter_history` in the specified `context` of the current kubeconfig.
    pub fn put_filter_history_item(&mut self, context: &str, item: HistoryItem, max_list_size: usize) {
        self.put_history_item_to(context, item, max_list_size, |c| &mut c.filter_history);
    }

    /// Removes an item from `filter_history` in the specified `context` of the current kubeconfig.
    pub fn remove_filter_history_item(&mut self, context: &str, item: &str) -> Option<HistoryItem> {
        self.remove_history_item_from(context, item, |c| &mut c.filter_history)
    }

    /// Assigns (or clears, with `None`) a key for an item in `filter_history`.
    pub fn set_filter_history_key(&mut self, context: &str, item: &str, key: Option<char>) -> bool {
        self.set_history_key(context, item, key, |c| &mut c.filter_history)
    }

    /// Gets `search_history` from the specified `context` of the current kubeconfig.
    pub fn search_history(&self, context: &str) -> &[HistoryItem] {
        self.get_history(context, |c| &c.search_history)
    }

    /// Puts item to `search_history` in the specified `context` of the current kubeconfig.
    pub fn put_search_history_item(&mut self, context: &str, item: HistoryItem, max_list_size: usize) {
        self.put_history_item_to(context, item, max_list_size, |c| &mut c.search_history);
    }

    /// Removes an item from `search_history` in the specified `context` of the current kubeconfig.
    pub fn remove_search_history_item(&mut self, context: &str, item: &str) -> Option<HistoryItem> {
        self.remove_history_item_from(context, item, |c| &mut c.search_history)
    }

    /// Assigns (or clears, with `None`) a key for an item in `search_history`.
    pub fn set_search_history_key(&mut self, context: &str, item: &str, key: Option<char>) -> bool {
        self.set_history_key(context, item, key, |c| &mut c.search_history)
    }

    /// Gets `namespace_history` from the specified `context` of the current kubeconfig.
    pub fn namespace_history(&self, context: &str) -> &[HistoryItem] {
        self.get_history(context, |c| &c.namespace_history)
    }

    /// Puts item to `namespace_history` in the specified `context` of the current kubeconfig.
    pub fn put_namespace_history_item(&mut self, context: &str, item: HistoryItem, max_list_size: usize) {
        self.put_history_item_to(context, item, max_list_size, |c| &mut c.namespace_history);
    }

    /// Removes an item from `namespace_history` in the specified `context` of the current kubeconfig.
    pub fn remove_namespace_history_item(&mut self, context: &str, item: &str) -> Option<HistoryItem> {
        self.remove_history_item_from(context, item, |c| &mut c.namespace_history)
    }

    /// Assigns (or clears, with `None`) a key for an item in `namespace_history`.
    pub fn set_namespace_history_key(&mut self, context: &str, item: &str, key: Option<char>) -> bool {
        self.set_history_key(context, item, key, |c| &mut c.namespace_history)
    }

    fn config_key(&self) -> &str {
        self.current_hash.as_deref().unwrap_or("default")
    }

    fn current_config(&self) -> Option<&KubeConfig> {
        self.kubeconfigs.get(self.config_key())
    }

    fn current_config_mut(&mut self) -> Option<&mut KubeConfig> {
        self.kubeconfigs.get_mut(self.current_hash.as_deref().unwrap_or("default"))
    }

    fn context(&self, name: &str) -> Option<&ContextInfo> {
        self.current_config()?.contexts.iter().find(|c| c.name == name)
    }

    fn context_mut(&mut self, name: &str) -> Option<&mut ContextInfo> {
        self.current_config_mut()?.contexts.iter_mut().find(|c| c.name == name)
    }

    fn get_history<'a>(&'a self, context: &str, field: fn(&'a ContextInfo) -> &'a Vec<HistoryItem>) -> &'a [HistoryItem] {
        match self.context(context) {
            Some(ctx) => field(ctx),
            None => &[],
        }
    }

    fn put_history_item_to(
        &mut self,
        context: &str,
        item: HistoryItem,
        max_list_size: usize,
        field: fn(&mut ContextInfo) -> &mut Vec<HistoryItem>,
    ) {
        if let Some(ctx) = self.context_mut(context) {
            add_history_item(field(ctx), item, max_list_size);
        }
    }

    fn remove_history_item_from(
        &mut self,
        context: &str,
        item: &str,
        field: fn(&mut ContextInfo) -> &mut Vec<HistoryItem>,
    ) -> Option<HistoryItem> {
        if item.is_empty() {
            return None;
        }

        let list = field(self.context_mut(context)?);
        let index = list.iter().position(|i| i.value == item)?;
        Some(list.remove(index))
    }

    fn set_history_key(
        &mut self,
        context: &str,
        item: &str,
        key: Option<char>,
        field: fn(&mut ContextInfo) -> &mut Vec<HistoryItem>,
    ) -> bool {
        if key.is_some_and(|k| !k.is_ascii_digit()) {
            return false;
        }

        let Some(ctx) = self.context_mut(context) else { return false };
        let list = field(ctx);
        let Some(index) = list.iter().position(|i| i.value == item) else {
            return false;
        };

        if key.is_some() {
            for other in list.iter_mut().filter(|i| i.key == key) {
                other.key = None;
            }
        }

        list[index].key = key;
        true
    }
}

impl Persistable<History> for History {
    /// Returns the default history file path.
    fn default_path() -> PathBuf {
        Config::data_dir().join("history.yaml")
    }

    async fn load(path: &Path) -> Result<History, ConfigError> {
        let mut file = File::open(path).await?;

        let mut history_str = String::new();
        file.read_to_string(&mut history_str).await?;

        Ok(serde_saphyr::from_str::<History>(&history_str)?)
    }

    async fn save(&self, path: &Path) -> Result<(), ConfigError> {
        let history_str = serde_saphyr::to_string(self)?;
        let temp_path = path.with_extension(format!("{}.tmp", std::process::id()));

        let mut file = File::create(&temp_path).await?;
        file.write_all(history_str.as_bytes()).await?;
        file.sync_all().await?;
        drop(file);

        fs::rename(&temp_path, path).await?;

        Ok(())
    }
}

/// History item with creation time.
#[derive(Clone)]
pub struct HistoryItem {
    pub value: String,
    pub creation_time: SystemTime,
    key: Option<char>,
}

impl HistoryItem {
    /// Returns the shortcut key assigned to this item.
    pub fn key(&self) -> Option<char> {
        self.key
    }
}

impl fmt::Display for HistoryItem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let timestamp = self.creation_time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        write!(f, "{}::{}", self.value, timestamp)?;

        if let Some(key) = self.key {
            write!(f, "::@{key}")?;
        }

        Ok(())
    }
}

impl Serialize for HistoryItem {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for HistoryItem {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct HistoryItemVisitor;

        impl Visitor<'_> for HistoryItemVisitor {
            type Value = HistoryItem;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a string in the format `value::timestamp`")
            }

            fn visit_str<E: de::Error>(self, s: &str) -> Result<Self::Value, E> {
                let (rest, key) = s
                    .rsplit_once("::@")
                    .and_then(|(rest, key)| Some((rest, Some(parse_key(key)?))))
                    .unwrap_or((s, None));

                let parsed = rest
                    .rsplit_once("::")
                    .and_then(|(value, timestamp)| Some((value, timestamp.parse::<u64>().ok()?)));

                let Some((value, timestamp)) = parsed else {
                    return Ok(HistoryItem {
                        key,
                        ..HistoryItem::from(rest)
                    });
                };

                let creation_time = UNIX_EPOCH
                    .checked_add(Duration::from_secs(timestamp))
                    .ok_or_else(|| E::custom("timestamp out of range"))?;

                Ok(HistoryItem {
                    value: value.to_owned(),
                    creation_time,
                    key,
                })
            }
        }

        deserializer.deserialize_str(HistoryItemVisitor)
    }
}

impl From<&str> for HistoryItem {
    fn from(value: &str) -> Self {
        Self {
            value: value.to_owned(),
            creation_time: SystemTime::now(),
            key: None,
        }
    }
}

fn add_history_item(list: &mut Vec<HistoryItem>, mut item: HistoryItem, max_list_size: usize) {
    if item.value.is_empty() {
        return;
    }

    match list.iter_mut().find(|i| i.value == item.value) {
        Some(existing) => {
            item.key = existing.key;
            *existing = item;
        },
        None => list.push(item),
    }

    while list.iter().filter(|i| i.key.is_none()).count() > max_list_size {
        let oldest = list
            .iter()
            .enumerate()
            .filter(|(_, i)| i.key.is_none())
            .min_by_key(|(_, i)| i.creation_time)
            .map(|(index, _)| index);
        let Some(index) = oldest else { break };
        list.remove(index);
    }
}

fn parse_key(s: &str) -> Option<char> {
    let mut chars = s.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_digit() => Some(c),
        _ => None,
    }
}
