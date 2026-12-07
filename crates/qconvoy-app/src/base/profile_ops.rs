//! Profile commands, their dialogs and the shared worker results.

use std::path::PathBuf;

use log::warn;
use qconvoy_core::escape;

use super::{Base, BaseEvent, ProfileAsk};
use crate::catalog::{self, Text};
use crate::enablement::{Enabled, Reason, first};
use crate::fields::Fields;
use crate::keymap::CommandId;
use crate::profiles::{self, ProfileError, ProfileId};
use crate::tasks::Site;
use crate::view::{Answer, Ask, FileKind, Request, WindowView};

impl<M: Send + 'static, F: Fields, P> Base<M, F, P> {
    /// Applies a shared worker result.
    pub fn event(&mut self, view: &mut dyn WindowView, event: BaseEvent<F>) {
        match event {
            // The writer logged it.
            BaseEvent::SaveFailed(e) => self.set_status(view, e),
            BaseEvent::UpdateChecked {
                seq,
                manual,
                channel,
                result,
                install,
            } => self.update_checked(view, seq, manual, channel, result, install),
            BaseEvent::Exported(Ok(path)) => {
                let text = catalog::exported(&escape::path(&path));
                self.set_status(view, text);
            }
            BaseEvent::Exported(Err(e))
            | BaseEvent::Imported(Err(e))
            | BaseEvent::LogFolder(Err(e)) => self.fail(view, e),
            BaseEvent::LogFolder(Ok(dir)) => view.request(Request::OpenFolder(dir)),
            BaseEvent::Imported(Ok((profile, warnings))) => {
                warnings.iter().for_each(|w| warn!("{w}"));
                let name = profile.name.clone();
                match self.profiles.import(profile) {
                    Ok(true) => {
                        self.render_profiles(view);
                        self.save_profiles(view);
                        self.set_status(view, catalog::imported(&name));
                    }
                    Ok(false) => self.set_status(view, catalog::already_present(&name)),
                    Err(e) => self.set_status(view, catalog::profile_error(e).to_string()),
                }
            }
        }
    }

    /// Starts a profile command on the profile at `index` in the list, or
    /// on the selected profile; `wrap` maps a dialog to the program's
    /// pending type.
    pub fn profile_command(
        &mut self,
        view: &mut dyn WindowView,
        id: CommandId,
        index: Option<usize>,
        wrap: fn(ProfileAsk) -> P,
    ) {
        let target = match index {
            Some(i) => self.profiles.list().get(i),
            None => self.profiles.selected(),
        };
        let selected = target.map(|p| (p.id.clone(), p.name.clone()));
        match (id, selected) {
            (CommandId::SaveProfile, Some((pid, _))) => {
                if self.profiles.update(&pid, self.fields.clone()).is_ok() {
                    self.save_profiles(view);
                }
            }
            (CommandId::SaveProfile | CommandId::SaveProfileAs, _) => {
                let ask = Ask::Text {
                    title: catalog::text(Text::SaveProfileAsTitle),
                    prompt: catalog::text(Text::ProfileNamePrompt),
                    initial: String::new(),
                };
                self.ask(view, ask, wrap(ProfileAsk::SaveAs));
            }
            (CommandId::RenameProfile, Some((pid, name))) => {
                let ask = Ask::Text {
                    title: catalog::text(Text::RenameProfileTitle),
                    prompt: catalog::text(Text::ProfileNamePrompt),
                    initial: name,
                };
                self.ask(view, ask, wrap(ProfileAsk::Rename(pid)));
            }
            (CommandId::DeleteProfile, Some((pid, name))) => {
                let ask = Ask::Confirm {
                    title: catalog::text(Text::DeleteProfileTitle),
                    text: catalog::confirm_delete_profile(&name),
                };
                self.ask(view, ask, wrap(ProfileAsk::Delete(pid)));
            }
            (CommandId::ExportProfile, Some((pid, _))) => {
                self.ask(
                    view,
                    Ask::Save(FileKind::Profile),
                    wrap(ProfileAsk::Export(pid)),
                );
            }
            (CommandId::ImportProfile, _) => {
                self.ask(view, Ask::Open(FileKind::Profile), wrap(ProfileAsk::Import));
            }
            _ => {}
        }
    }

    /// Applies the answer to a profile dialog.
    pub fn profile_answer(&mut self, view: &mut dyn WindowView, ask: ProfileAsk, answer: Answer) {
        let result = match (ask, answer) {
            (ProfileAsk::SaveAs, Answer::Text(name)) => ProfileId::fresh()
                .map_err(|e| e.to_string())
                .and_then(|id| {
                    self.profiles
                        .add(id, &name, self.fields.clone())
                        .map_err(|e| catalog::profile_error(e).to_string())
                }),
            (ProfileAsk::Rename(id), Answer::Text(name)) => self
                .profiles
                .rename(&id, &name)
                .map_err(|e| catalog::profile_error(e).to_string()),
            (ProfileAsk::Delete(id), Answer::Yes) => self
                .profiles
                .delete(&id)
                .map_err(|e| catalog::profile_error(e).to_string()),
            (ProfileAsk::Export(id), Answer::Path(path)) => {
                self.export(view, &id, path);
                return;
            }
            (ProfileAsk::Import, Answer::Path(path)) => {
                self.import(view, path);
                return;
            }
            _ => return,
        };
        match result {
            Ok(()) => {
                self.render_profiles(view);
                self.save_profiles(view);
            }
            Err(text) => self.set_status(view, text),
        }
    }

    fn export(&mut self, view: &mut dyn WindowView, id: &ProfileId, path: PathBuf) {
        let Some(profile) = self.profiles.get(id) else {
            return;
        };
        let stored = profiles::exported(profile, &self.settings);
        let wrap = self.wrap;
        let started = self.tasks.start(Site::ExportProfile, None, move |_| {
            let r = stored
                .save(&path)
                .map(|()| path.clone())
                .map_err(|e| format!("{}: {e}", escape::path(&path)));
            Some(wrap(BaseEvent::Exported(r)))
        });
        self.started(view, started);
    }

    fn import(&mut self, view: &mut dyn WindowView, path: PathBuf) {
        if self.profiles.list().len() >= profiles::MAX_PROFILES {
            self.set_status(view, catalog::profile_error(ProfileError::Full).to_string());
            return;
        }
        let settings = self.settings.clone();
        let wrap = self.wrap;
        let started = self.tasks.start(Site::ImportProfile, None, move |_| {
            Some(wrap(BaseEvent::Imported(profiles::read_export(
                &path, &settings,
            ))))
        });
        self.started(view, started);
    }

    /// The enabled state of a Manage Profiles button on the list row
    /// `index`: Rename, Delete and Export need a row, Import room.
    pub fn manage_state(&self, id: CommandId, index: Option<usize>) -> Enabled {
        let row = (
            index.is_some_and(|i| i < self.profiles.list().len()),
            Reason::NoProfile,
        );
        match id {
            CommandId::RenameProfile | CommandId::DeleteProfile | CommandId::ExportProfile => {
                first(&[(!self.busy(), Reason::Busy), row])
            }
            other => self.profile_state(other),
        }
    }

    /// The enabled state of a profile command; `Ok` for other commands.
    pub fn profile_state(&self, id: CommandId) -> Enabled {
        let not_busy = (!self.busy(), Reason::Busy);
        let room = (
            self.profiles.list().len() < profiles::MAX_PROFILES,
            Reason::ProfilesFull,
        );
        let chosen = (self.profiles.selected().is_some(), Reason::NoProfile);
        match id {
            CommandId::SaveProfile | CommandId::ManageProfiles => first(&[not_busy]),
            CommandId::SaveProfileAs | CommandId::ImportProfile => first(&[not_busy, room]),
            CommandId::RenameProfile | CommandId::DeleteProfile | CommandId::ExportProfile => {
                first(&[not_busy, chosen])
            }
            _ => Ok(()),
        }
    }
}
