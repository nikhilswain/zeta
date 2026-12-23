use zeta_core::Feature;
use zeta_settings::{FocusSettings, Settings};
use zeta_ui::window::{FocusChange, FocusView};
use zeta_win::{hotkeys::Hotkeys, monitor_focus::FocusHistory};

use crate::runtime::Runtime;

const IDS: [u32; 4] = [26, 27, 28, 29];

fn active(settings: &Settings) -> Option<&FocusSettings> {
    let focus = &settings.window_layout.focus;
    (settings.is_installed(Feature::WindowLayout) && focus.enabled).then_some(focus)
}

fn chords(focus: &FocusSettings) -> [&str; 4] {
    let [a, b, c] = &focus.display_keys;
    [&focus.key, a, b, c]
}

pub fn register(hotkeys: &mut Hotkeys, settings: &Settings, unavailable: &mut Vec<u32>) {
    let Some(focus) = active(settings) else {
        return;
    };
    for (id, key) in IDS
        .into_iter()
        .zip(chords(focus))
        .take(if focus.direct { 4 } else { 1 })
    {
        crate::register_chord(hotkeys, id, key, "monitor focus", unavailable);
    }
}

pub fn observe(history: &mut FocusHistory, settings: &Settings) {
    history.observe(active(settings).is_some_and(|f| f.remember));
}

pub fn handles(id: u32) -> bool {
    IDS.contains(&id)
}

pub fn switch(history: &mut FocusHistory, settings: &Settings, id: u32) {
    let Some(focus) = active(settings) else {
        return;
    };
    let Some(index) = IDS.iter().position(|&key| key == id) else {
        return;
    };
    if index != 0 && !focus.direct {
        return;
    }
    match history.switch(index.checked_sub(1), focus.remember, &focus.excluded) {
        Ok(Some(window)) => window.focus_input(focus.smart),
        Ok(None) => {}
        Err(err) => elog!("monitor focus: {err}"),
    }
}

pub fn view(runtime: &Runtime) -> FocusView {
    let f = &runtime.settings().window_layout.focus;
    let keys = chords(f);
    FocusView {
        enabled: f.enabled,
        remember: f.remember,
        direct: f.direct,
        smart: f.smart,
        excluded: f.excluded.clone(),
        keys: std::array::from_fn(|i| {
            (
                keys[i].into(),
                runtime.unavailable_hotkeys().contains(&IDS[i]),
            )
        }),
    }
}

pub fn update(f: &mut FocusSettings, change: FocusChange) {
    match change {
        FocusChange::Enable(on) => f.enabled = on,
        FocusChange::Remember(on) => f.remember = on,
        FocusChange::Smart(on) => f.smart = on,
        FocusChange::Direct(on) => f.direct = on,
        FocusChange::Key(0, key) => f.key = key,
        FocusChange::Key(index, key) => {
            if let Some(slot) = f.display_keys.get_mut(index - 1) {
                *slot = key
            }
        }
        FocusChange::Exclude(list) => f.excluded = list.trim().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_shortcuts_until_layout_and_focus_are_enabled() {
        let mut s = Settings::default();
        assert!(active(&s).is_none());
        let (mut installed, _) = s.availability();
        installed.uninstall(Feature::WindowLayout);
        s.set_availability(&installed);
        s.window_layout.focus.enabled = true;
        assert!(active(&s).is_none());
        installed.install(Feature::WindowLayout);
        s.set_availability(&installed);
        assert!(!active(&s).unwrap().smart);
        update(&mut s.window_layout.focus, FocusChange::Smart(true));
        assert!(active(&s).unwrap().smart);
        update(
            &mut s.window_layout.focus,
            FocusChange::Key(2, "Ctrl+F3".into()),
        );
        assert_eq!(chords(active(&s).unwrap())[2], "Ctrl+F3");
        update(&mut s.window_layout.focus, FocusChange::Enable(false));
        assert!(active(&s).is_none());
    }
}
