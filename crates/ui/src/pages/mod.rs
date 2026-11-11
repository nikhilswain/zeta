//! View models for the feature pages.

pub mod clean_url;
pub mod cleaner;
pub mod clipboard;
pub mod island;
pub mod keep_awake;
pub mod monitor;
pub mod ports;
pub mod processes;
pub mod scrolling;
pub mod uninstaller;
pub mod window_layout;

/// Labels and selected index for a dropdown over presets. A value set elsewhere
/// (`zeta --set`) that is not a preset is listed last so the dropdown never misreports it.
pub(crate) fn choices<T: Copy + PartialEq>(
    presets: &[T],
    current: T,
    label: impl Fn(T) -> String,
) -> (Vec<String>, usize) {
    let mut labels: Vec<String> = presets.iter().map(|&value| label(value)).collect();
    let index = match presets.iter().position(|&value| value == current) {
        Some(index) => index,
        None => {
            labels.push(label(current));
            labels.len() - 1
        }
    };
    (labels, index)
}
