use crate::{crispasr, whisper_models};

/// The model IDs also serve as persisted selections. Whisper retains the IDs
/// used by older configurations and the existing download cache.
pub fn choices() -> impl Iterator<Item = (&'static str, String)> {
    let whisper = whisper_models::MODELS
        .iter()
        .map(|model| (model.id, format!("Whisper · {}", model.id)));
    let crisp = crispasr::MODELS
        .iter()
        .map(|model| (model.id, model.label.into()));
    whisper.chain(crisp)
}
