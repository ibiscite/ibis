use super::*;

pub(crate) struct Module;

impl Source for Module {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: ID,
            label: "choice-library-file",
            control: SourceControl::ChooseFile,
        }
    }
}

impl Module {
    pub(crate) fn watch(
        &self,
        path: &Path,
        observation: Option<SourceSnapshot>,
        model: Snapshot,
        changed: ChangeSink,
    ) -> Result<SourceWatch, SourceError> {
        SourceWatch::with_library(path, observation, model, changed)
    }
}

impl Reader<Choice<'_>> for Module {
    type Output = Read;
    type Error = SourceError;
    fn read(&self, cx: Context<'_>, choice: Choice<'_>) -> Result<Read, SourceError> {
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
}
