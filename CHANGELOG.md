# Change Log

## WIP

### Features

- filter shortcuts: press `Alt+0` - `Alt+9` in the filter window to assign a number; press `0` - `9` in the resources view to apply the filter

### Bug Fixes

- fix mouse menu width for non-nerdfont symbols
- history file is now saved atomically

## 1.6.0 - 2026-12-20

### Features

- add scale deployment command palette action to deployments view

### Bug Fixes

- filter resource consumers in the background to avoid slow `used by` lists
- fix mouse menu width in shell views

## 1.5.0 - 2026-12-06

### Features

- add `trigger` command palette action to cron jobs view
- roll back deployment to the selected replica set revision
- add jump-to-owner navigation
- view consumers of the highlighted resource

### Bug Fixes

- fix `Ctrl` and mouse `ScrollUp` behaviour

## 1.4.0 - 2026-11-15

### Features

- add shell, cordon, uncordon and drain actions to nodes view
- add sanitize action to pods view

### Bug Fixes

- fix `detach shell` action in escape mode
- respect kubeconfig `insecure-skip-tls-verify` setting when `--insecure` is not provided
- fix statistics update (pods, containers count) in node view

## 1.3.0 - 2026-10-29

### Features

- add scrollbars to all views where content exceeds the viewport
- add remote file picker to the file transfer dialog
- allow uploading directories in the file transfer dialog

### Bug Fixes

- update `rustls-webpki` and `webpki-root-certs` to reject distrusted eMudhra intermediate CA certificates
- fix scrollable list resetting on mouse leave when `allow_no_selection` is true
- do not count WebSocket timeouts as errors in the port forwards view

## 1.2.0 - 2026-10-18

### Features

- allow to select symbol sets used in TUI: `NerdFont`, `Powerline` or `Plain`
- add read-only mode to the configuration (can be toggled with `Alt+Shift+R`)
- allow direct switching between YAML, logs and describe views

### Bug Fixes

- scroll while selecting logs do not update `bound to bottom` icon
- limit entries processed per tick to avoid UI freezing on large directories

## 1.1.0 - 2026-10-06

### Features

- add structured JSON, klog and logfmt log parsers to display formatted, human-readable logs
- wrap the pinned filter in `( ... ) &` to allow quickly narrowing results with an additional filter expression

## 1.0.1 - 2026-09-14

### Bug Fixes

- fix `themes` and `plugins` directories detection when b4n is installed via WinGet
- clicking on backdrop while asking user about copying assets no longer counts as a decision

## 1.0.0 - 2026-09-12

This is the 1.0.0 release of the `b4n` app. From now on, SemVer will be used for versioning.  
I believe `b4n` reached Minimum Viable Product some time ago and now has all the features I need for daily use.

### Features

- `Alt+↑` and `Alt+↓` now work with selections
- `Ctrl+→` and `Ctrl+←` now jump to the start of the word
- remember selection for undo and redo actions in edit mode
- ask user to copy assets if there are no `themes` and `plugins` directories

### Bug Fixes

- fix undo for whole-line selection removal when the last line is deleted

## 0.5.7 - 2026-08-27

### Features

- add `--cluster` and `--user` options to override context configuration
- add `--as` and `--as-group` options to impersonate a user during the session
- add `--client-cert`, `--client-key`, and `--ca` options for custom TLS authentication
- allow quitting the app using the mouse menu (namespaces view)
- enter key in CRDs view switches to the highlighted CRD's resources

### Bug Fixes

- fix mouse menu not working in YAML edit mode
- select shortest match when filtering command palette
- fix namespace not always being restored when switching to previous resource

## 0.5.6 - 2026-08-17

### Features

- separate option for plugins to color `kubectl describe` output
- configurable key bindings in edit mode
- add inputs to the plugins configuration

### Bug fixes

- fix `kubectl describe` plugin run
- do not create `default.yaml` theme file if it does not exist

### Breaking changes

- configuration files moved from `$HOME/.b4n/` to platform-specific directories:

  | Platform | Config | Data |
  |----------|--------|------|
  | Windows | `%LOCALAPPDATA%\b4n\config\config.yaml` | `%LOCALAPPDATA%\b4n\data\` |
  | macOS | `~/Library/Application Support/b4n/config/config.yaml` | `~/Library/Application Support/b4n/data/` |
  | Linux | `~/.config/b4n/config.yaml` | `~/.local/share/b4n/` |

  Migrate by copying your data (themes, plugins, etc.) from `$HOME/.b4n/` to the appropriate new locations, then delete the old directory. Run `b4n --show-dirs` to see the exact paths on your system.

## 0.5.5 - 2026-08-06

### Features

- add validation to the TextBox UI control
- show downloaded / uploaded bytes for file transfers
- allow opening the transfer file dialog in shell and attach views

### Bug fixes

- fix modal dialog for ephemeral container injection
- fix input validator behaviour
- do not propagate key events to shell or attach views that are consumed to enable shell escape mode

### Compatibility

- theme YAML files must be recreated or updated to match the current schema

## 0.5.4 - 2026-07-30

### Features

- extend modal dialogs with TextBox UI control
- add separate color for input accept buttons
- add files transfer to and from containers

### Compatibility

- theme YAML files must be recreated or updated to match the current schema

## 0.5.3 - 2026-07-14

### Features

- add ephemeral containers support
- highlight command palette accept button on mouse move

### Bug fixes

- fix cursor start position in the new resource view

## 0.5.2 - 2026-07-07

### Features

- add terminal settings (`system_cursor` and `scrollback_lines`) to the configuration file
- new option `auto_mouse` for interactive plugins
- new option `yaml_output` to highlight plugin output as YAML

### Bug fixes

- fix command palette highlights wrong item on the list
- react to cursor shape changes in shell, attach, and plugin views

## 0.5.1 - 2026-07-01

### Features

- add simple plugins system that can extend resources view
- use serde-saphyr instead of deprecated serde_yaml crate

### Bug fixes

- fix WINDOW column for PodMetrics kind
- fix key binding for `show YAML` command in describe view
- fix selection behaviour for left mouse button triple click

## 0.5.0 - 2026-06-19

### Features

- add columns for CSIDriver, CSINode, CSIStorageCapacity and PriorityLevelConfiguration kinds
- additional data sections for CronJobs, DaemonSets, Deployments, PersistentVolumes, PersistentVolumeClaims, ReplicaSets, Services and StatefulSets in describe view
- allow switching between YAML and describe views

### Bug fixes

- display more than 999 days in AGE column

## 0.4.9 - 2026-05-31

### Features

- possibility to save YAML and logs to a file
- additional sections for Pod and Node resources in describe view
- allow to stop port forwarding rules from mouse menu in Pods view

### Bug fixes

- disable filter pin on context change
- fix node status extraction
- do not send default terminal size in shell and attach views
- fix navigate into behaviour in command palette steps

## 0.4.8 - 2026-05-04

### Features

- prepend app name to app errors in logs view for clarity
- show port forward indicator in pods view
- add initial describe view for Kubernetes resources

### Bug fixes

- fix mouse triple-clicks in content views
- do not display the first stream timeout error in logs view
- fix the longest line calculation in edit mode
- fix header for views with no coordinates displayed

### Compatibility

- theme YAML files must be recreated or updated to match the current schema

## 0.4.7 - 2026-04-14

### Features

- allow capturing mouse events in attach view and shell view
- automatically detect cursor key and mouse modes in shell view

### Bug fixes

- fix `Backspace` and `Enter` keys in attach view
- remember namespace for previously selected resource
- fix `AGE` column in container view

## 0.4.6 - 2026-04-08

### Features

- add prefixes for resources view filtering (`ns:` namespace, `n:` name, `a:` annotations, `l:` labels)
- pin active filter across resources with `Ctrl+P`
- validate and remember manually entered namespaces
- add attach command for containers
- allow selecting and copying text in shell and attach view when mouse support is enabled

### Bug fixes

- run save configuration tasks sequentially
- fix pasting clipboard text containing non-ASCII characters
- preserve filter on port forward list update

### Compatibility

- history YAML file schema has changed; the file will be replaced on the first app run
- back up `history.yaml` file if needed
- theme YAML files must be recreated or updated to match the current schema

## 0.4.5 - 2026-03-24

### Features

- fetch earlier logs by pressing `UP` key in logs view (one container view only)
- add example themes with fixed colors

### Bug fixes

- fix filter settings on context change
- remember filter for previous resource view
- fix rmb behaviour for mouse menu

### Compatibility

- theme YAML files must be recreated or updated to match the current schema

## 0.4.4 - 2026-03-14

### Features

- select whole line by mouse triple click
- allow pasting clipboard text in the shell view and in text inputs
- add hover indicator for side selects

### Bug fixes

- fix filter settings in the resources view
- fix undo bug when cutting text from the line end
- allow pasting clipboard text even if it contains only a new line
- do not show metrics columns when there is no metrics server
- allow namespace duplication with create new resource

## 0.4.3 - 2026-03-02

### Features

- add cache to the resources view

### Bug fixes

- fix ignore resource version
- do not allow namespace change in the containers view

### Compatibility

- theme YAML files must be recreated or updated to match the current schema

## 0.4.2 - 2026-02-15

### Features

- add ignore resource version in save dialog for conflicted resources
- show theme loading / deserializing errors in the UI
- allow to cleanup stale port-forwarding rules

### Bug fixes

- fix port forward columns do not resize on new data
- report init containers stream close with finishedAt date
- fix colors display in logs
- allow null for labels in YAML patch

## 0.4.1 - 2026-02-10

### Features

- view combined logs for all containers in a pod

### Bug fixes

- do not wait on CRDs for OOB resources
- fix double click behaviour for word select

### Compatibility

- theme YAML files must be recreated or updated to match the current schema

## 0.4.0 - 2026-02-02

### Features

- add hint for closing edit mode / saving content
- add hint for resources filter
- add key binding to open context menu
- allow changing namespace by typing it

### Bug fixes

- fix pods statistics for restricted users
- fix connection status indication
- fix sorting for memory and CPU columns

## 0.3.9 - 2026-01-26

### Features

- add animated spinner for wait indication
- allow copying messages from footer history pane
- add delete functionality for search and filter items
- add columns for EndpointSlice, RoleBinding and PriorityClass kinds
- add `copy name` to the mouse menu in the resources view

### Bug fixes

- fix roles display in the nodes view
- prevent exit on `back` click in menu if YAML is modified
- fix new line characters display in the footer

## 0.3.8 - 2026-01-14

### Features

- add copy command to the resources view
- show keyboard shortcuts in the command palette
- add hint explaining how to open the command palette

### Bug fixes

- fix incorrect scope change when switching in the resources view

### Compatibility

- theme YAML files must be recreated or updated to match the current schema

## 0.3.7 - 2025-12-31

### Features

- add footer messages history pane
- add columns for Endpoints, NetworkPolicy and ServiceAccount kinds

### Bug fixes

- fix `b4n` behaviour for restricted users
- fix backoff mechanism for watched resources

### Compatibility

- theme YAML files must be recreated or updated to match the current schema

## 0.3.6 - 2025-12-26

### Features

- add propagation policy to the delete resources dialog
- add columns for PersistentVolume and PersistentVolumeClaim kinds
- add command palette aliases
- track mouse movement in dialogs and menus

### Compatibility

- theme YAML files must be recreated or updated to match the current schema

## 0.3.5 - 2025-12-14

### Features

- add a dedicated menu under the right mouse button
- add support for CTRL+A in resources view
- include the resource's `uid` in the delete precondition

### Bug fixes

- fix syntax highlighting for `'` and `"` characters
- sanitize clipboard text before insertion
- hide the `delete` option if a resource does not support it
- reload YAML syntax colors on theme change

### Compatibility

- theme YAML files must be recreated or updated to match the current schema

## 0.3.4 - 2025-12-09

### Features

- allow status patching for new and edited resources
- add `logs.timestamps` to the configuration

### Bug fixes

- fix logs behaviour for the `stick to bottom` function
- fix an issue where search-match highlights were not hidden when scrolled out of view
- fix cursor flickering when a fallback shell is used

## 0.3.3 - 2025-12-07

### Features

- add creation of new Kubernetes resources from YAML specifications
- add support for CTRL+A in YAML view and in edit mode

## 0.3.2 - 2025-11-29

### Features

- insert extra spaces between columns when the terminal width allows it
- allow `Reset` to be used as a foreground cursor color
- add support for CTRL+C, CTRL+X, and CTRL+V in edit mode
- enable CTRL+D to delete the current line in edit mode

### Bug fixes

- convert tabs to spaces in logs to avoid display issues
- fix text insertion at end-of-line in content view

## 0.3.1 - 2025-11-26

### Features

- add columns for Ingress kind

### Bug fixes

- fix behaviour of the SHIFT key during text selection
- fix mouse sorting for columns with spaces in their names

## 0.3.0 - 2025-11-25

### Features

- add the ability to select, copy and cut text in the YAML view

### Bug fixes

- fix filter behaviour for previous resources
- fix syntax highlighting for multiline changes
- improve JSONPath support for Custom Resource Definitions
- fix the YAML syntax definition file

### Compatibility

- theme YAML files must be recreated or updated to match the current schema

## 0.2.9 - 2025-11-10

### Features

- add an option to remove finalizers before resource deletion
- enable horizontal scrolling in the resources view (use CTRL + navigation keys / mouse)
- add an additional breadcrumb trail in the footer (shown when previous resource history is available)

### Bug fixes

- select pods resource in the right selector when in the containers view
- position the cursor on the current search match when entering edit mode

### Compatibility

- theme YAML files must be recreated or updated to match the current schema

## 0.2.8 - 2025-10-25

### Features

- add scoping for Nodes, Services, Deployments, ReplicaSets, StatefulSets and DaemonSets
- allow going back from involved object
- add icon and kind indicator for previous resource
- remember filter and sort options for previous resources

### Bug fixes

- show cursor for all command palette steps
- do not allow opening command palette while in edit mode
- fix enter behaviour on text paste

### Compatibility

- theme YAML files must be recreated or updated to match the current schema

## 0.2.7 - 2025-10-19

### Features

- add Undo (Ctrl+Z) and Redo (Ctrl+Y) to edit mode

### Bug fixes

- fix input widget scroll behaviour
- fix content page scroll behaviour
- fix calculation of the longest line in content widget

## 0.2.6 - 2025-10-14

### Bug fixes

- decode secret before switching to edit mode
- encode secret before applying / patching the resource
- hide search before switching to edit mode

## 0.2.5 - 2025-10-12

### Features

- add edit mode to the YAML view
- add `terminate immediately` option to resource deletion

### Compatibility

- theme YAML files must be recreated or updated to match the current schema

## 0.2.4 - 2025-09-29

### Features

- allow multiple versions of the same resource in selectors

### Bug fixes

- fix row display issue in the command palette
- use plural kind names when navigating from involved objects

## 0.2.3 - 2025-09-27

### Features

- add option to navigate to the involved object for the selected resource

### Bug fixes

- fix bug that allowed opening the resource selector when `b4n` was disconnected from the k8s cluster

## 0.2.2 - 2025-09-25

### Features

- view events for the highlighted resource

### Bug fixes

- fix namespace handling in port forwards view

## 0.2.1 - 2025-09-20

### Features

- support for mouse interaction in the terminal interface

### Bug fixes

- fix cpu and memory metrics not refreshing correctly in the active view

## 0.2.0 - 2025-09-08

### Features

- show cpu and memory metrics for pods and nodes
- allow insecure connections
- add columns for CustomResourceDefinition kind
- add columns for Node kind

### Bug fixes

- fix clipboard behaviour on Linux
- fix observer to support resources that are not watchable
- preserve namespace for clustered resources

## 0.1.9 - 2025-08-23

### Features

- customizable key bindings
- added Linux build to the release workflow

### Bug fixes

- fixed issue with navigating to the next highlighted search match
- port forward can now be correctly removed from the list

## 0.1.8 - 2025-08-02

### Features

- search within YAML configurations and logs

## 0.1.7 - 2025-07-17

### Features

- display columns defined in custom resources

## 0.1.6 - 2025-07-01

### Features

- enable port forwarding for the highlighted container

## 0.1.5 - 2025-05-15

### Features

- attach to the highlighted container's shell

## 0.1.4 - 2025-04-08

### Features

- toggle timestamps in logs by pressing `t`
- add views for the following resource types: DaemonSets, Deployments, Events, Jobs, ReplicaSets and StatefulSets

### Bug fixes

- ensure the resource group is respected in the YAML view and during resource deletion

## 0.1.3 - 2025-04-04

### Features

- display logs by pressing `ENTER`, `l` or `p` on the selected container
- add init containers to the containers view
- add a disconnection indicator to the YAML view

## 0.1.2 - 2025-03-24

### Features

- display containers of a pod by pressing `ENTER` on the selected pod

## 0.1.1 - 2025-03-20

### Features

- decode the selected resource by pressing `x` in the resources list

## 0.1.0 - 2025-03-18

This is the first release of `b4n` app.  
As the project is still in its early stages of development, the list of features is limited but sufficient for conveniently displaying Kubernetes resources in YAML format.

### Features

- view a list of Kubernetes resources
- display YAML of selected resources
- delete selected resources
