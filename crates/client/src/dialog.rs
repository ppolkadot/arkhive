use std::io;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;

use eframe::egui::Context;
use rfd::FileDialog;
use shared::api::ATTACHMENT_EXTENSIONS;

use crate::i18n::{Key, Lang, t};

pub struct Selection {
    pub id: String,
    pub name: Option<String>,
}

#[derive(Default)]
pub struct Dialog {
    pending: Option<Pending>,
}

struct Pending {
    selection: Option<Selection>,
    result: mpsc::Receiver<Option<PathBuf>>,
}

impl Dialog {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn start(
        &mut self,
        frame: &eframe::Frame,
        ctx: &Context,
        lang: Lang,
        selection: Selection,
    ) -> io::Result<()> {
        let dialog = FileDialog::new().set_parent(frame);
        let (dialog, save) = match &selection.name {
            Some(name) => (
                dialog
                    .set_title(t(lang, Key::SaveAttachment))
                    .set_file_name(name),
                true,
            ),
            None => (
                dialog
                    .set_title(t(lang, Key::Attach))
                    .add_filter(t(lang, Key::SupportedFiles), attachment_filter()),
                false,
            ),
        };
        self.start_with(ctx, selection, move || {
            if save {
                dialog.save_file()
            } else {
                dialog.pick_file()
            }
        })
    }

    fn start_with(
        &mut self,
        ctx: &Context,
        selection: Selection,
        pick: impl FnOnce() -> Option<PathBuf> + Send + 'static,
    ) -> io::Result<()> {
        if self.busy() {
            return Ok(());
        }
        let ctx = ctx.clone();
        let (send, result) = mpsc::channel();
        thread::Builder::new()
            .name("arkhive-file-dialog".into())
            .spawn(move || {
                let _ = send.send(pick());
                ctx.request_repaint();
            })?;
        self.pending = Some(Pending {
            selection: Some(selection),
            result,
        });
        Ok(())
    }

    pub fn invalidate(&mut self) {
        if let Some(pending) = &mut self.pending {
            pending.selection = None;
        }
    }

    pub fn poll(&mut self) -> Option<(Selection, PathBuf)> {
        let result = self.pending.as_ref()?.result.try_recv();
        if matches!(result, Err(mpsc::TryRecvError::Empty)) {
            return None;
        }
        let selection = self.pending.take()?.selection?;
        Some((selection, result.ok()??))
    }
}

fn attachment_filter() -> &'static [&'static str] {
    ATTACHMENT_EXTENSIONS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_filter_contains_the_supported_extensions() {
        assert_eq!(
            attachment_filter(),
            ["png", "jpg", "jpeg", "pdf", "txt", "csv"]
        );
    }

    #[test]
    fn an_open_picker_blocks_another_and_can_discard_its_result() {
        let mut dialog = Dialog::default();
        let ctx = Context::default();
        let selection = |id: &str| Selection {
            id: id.into(),
            name: None,
        };
        let (release, blocked) = mpsc::channel::<()>();
        dialog
            .start_with(&ctx, selection("left"), move || {
                blocked.recv().unwrap();
                Some("first.txt".into())
            })
            .unwrap();
        dialog
            .start_with(&ctx, selection("right"), || Some("second.txt".into()))
            .unwrap();
        assert_eq!(
            dialog
                .pending
                .as_ref()
                .unwrap()
                .selection
                .as_ref()
                .unwrap()
                .id,
            "left"
        );

        dialog.invalidate();
        assert!(dialog.busy());
        release.send(()).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while dialog.busy() {
            assert!(dialog.poll().is_none());
            assert!(std::time::Instant::now() < deadline);
            thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}
