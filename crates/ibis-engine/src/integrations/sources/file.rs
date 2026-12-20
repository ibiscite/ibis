use super::*;

pub(super) struct Module;

impl Source for Module {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: ID,
            label: "choice-library-file",
            control: SourceControl::ChooseFile,
        }
    }

    fn find(&self, _: &Path) -> Vec<FoundFile> {
        // The native chooser supplies this path.
        Vec::new()
    }
}

pub(super) fn read(cx: Context<'_>, choice: Choice<'_>) -> Result<Read, SourceError> {
    let cancelled = || cx.cancel.is_cancelled();
    if cancelled() {
        return Err(SourceError::Cancelled);
    }
    let (loaded, observation) = match choice {
        Choice::Open(path) => {
            if let Some(cache) = cx.loads {
                let (loaded, observation, revision) = cache.open(path, &cancelled)?;
                return Ok(Read {
                    loaded,
                    observation,
                    revision,
                });
            }
            ibis_sources::load_file_snapshot(path, &cancelled)?
        }
        Choice::Reload(path, previous) => ibis_sources::reload_file_snapshot(path, Some(previous), &cancelled)?,
    };
    Ok(Read {
        loaded,
        observation,
        revision: None,
    })
}
