//! File > Export CLI Configuration: the current Send settings as a
//! `qconvoy.toml` the `qconvoy` CLI reads with `--config`.
//!
//! The file holds `[send]` `peer`, `sessions` and `key_file` and never the
//! key: a key entered as text and not saved to a file is left out, so the
//! CLI reads `QCONVOY_KEY` or prompts. `key_file` is absolute, since the CLI
//! resolves a relative path against its own base, not the file's folder.

use std::path::PathBuf;

use qconvoy_core::config::{self, Config, SendSection};
use qconvoy_core::escape;
use qconvoy_core::settings::Settings;

use super::{SendController, SendMsg};
use crate::catalog;
use crate::fields::SendFields;
use crate::tasks::Site;
use crate::view::SendView;

/// The CLI configuration for `fields`.
pub fn cli_config(fields: &SendFields, settings: &Settings) -> Config {
    Config {
        send: SendSection {
            peer: fields.peer(),
            sessions: Some(usize::from(fields.sessions)),
            key_file: fields.key_file.as_deref().map(|p| settings.resolve_path(p)),
            ..SendSection::default()
        },
        ..Config::default()
    }
}

impl<V: SendView> SendController<V> {
    pub(super) fn export_cli(&mut self, path: PathBuf) {
        let file = cli_config(&self.base.fields, &self.base.settings);
        let started = self
            .base
            .tasks
            .start(Site::ExportCliConfig, None, move |_| {
                let r = config::save(&path, &file)
                    .map(|()| path.clone())
                    .map_err(|e| format!("{}: {e}", escape::path(&path)));
                Some(SendMsg::CliExported(r))
            });
        self.base.started(&mut self.view, started);
    }

    pub(super) fn cli_exported(&mut self, result: Result<PathBuf, String>) {
        match result {
            Ok(path) => {
                let text = catalog::cli_exported(&escape::path(&path));
                self.base.set_status(&mut self.view, text);
            }
            Err(e) => self.base.fail(&mut self.view, e),
        }
    }
}
