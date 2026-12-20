//! `baudelaire id`: give every page that has none a stable id.

use clap::Args;

use super::{Cx, Run};
use crate::content::{Discovery, Stamp, Uid};
use crate::error::{BaudelaireErrorKind, ContentError, Result};
use crate::ui::Paths;

/// Writes into content files, and nothing else: a page that already carries an
/// id is not opened.
#[derive(Args, Debug, Clone, Default)]
pub struct IdArgs;

impl Run for IdArgs {
    fn run(&self, cx: &Cx) -> Result<()> {
        let config = cx.announced("stamping")?;
        let theme = crate::theme::Theme::of(&config)?;
        let project =
            crate::world::Project::new(&config, crate::engine::Mode::Build, theme.as_ref())?;
        let mut stamped = 0usize;
        let mut refused = Vec::new();
        for page in Discovery::all(&config, &project)?
            .iter()
            .flat_map(|collection| &collection.pages)
            .filter(|page| page.uid().is_none())
        {
            let text = crate::fs::read_to_string(&page.source)?;
            let uid = Uid::generate().map_err(ContentError::from)?;
            match Stamp::new(&page.source, &text, &page.data, uid).edit() {
                Ok(edit) => {
                    crate::fs::write(&page.source, edit.apply(&text))?;
                    cx.ui.done(format_args!(
                        "stamped {} {uid}",
                        Paths(&page.source.display().to_string())
                    ));
                    stamped += 1;
                }
                Err(BaudelaireErrorKind::Content(error)) if error.refusal().is_some() => {
                    refused.push(*error);
                }
                Err(error) => return Err(error),
            }
        }
        cx.ui.done(format_args!(
            "stamped {stamped} {}",
            if stamped == 1 { "page" } else { "pages" }
        ));
        if refused.is_empty() {
            Ok(())
        } else {
            Err(ContentError::unstamped(refused).into())
        }
    }
}
