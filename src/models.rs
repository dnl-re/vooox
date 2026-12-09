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

pub fn downloaded() -> Vec<&'static str> {
    let whisper = whisper_models::MODELS
        .iter()
        .filter(|model| whisper_models::is_downloaded(model.id))
        .map(|model| model.id);
    let crisp = crispasr::MODELS
        .iter()
        .filter(|model| model.path().is_file())
        .map(|model| model.id);
    whisper.chain(crisp).collect()
}

pub fn menu_choices<'a>(
    downloaded: &'a [&str],
    active: Option<&'a str>,
) -> impl Iterator<Item = (&'static str, String)> + 'a {
    choices().map(move |(id, mut label)| {
        if active != Some(id) && !downloaded.contains(&id) {
            label.push_str(" · nicht heruntergeladen");
        }
        (id, label)
    })
}
