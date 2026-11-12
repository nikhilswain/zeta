// SPDX-License-Identifier: GPL-3.0-or-later
//! Esc closes confirm bars and inline forms.

use slint::ComponentHandle;
use slint::platform::{Key, WindowEvent};

slint::slint! {
    import { LineEdit } from "std-widgets.slint";
    import { InfoBar, EscCloses } from "ui/controls.slint";
    export component Probe inherits Window {
        width: 400px;
        height: 200px;
        in-out property <bool> asking;
        in-out property <bool> adding;
        out property <int> cancels;
        VerticalLayout {
            if root.asking: InfoBar {
                message: "Sure?";
                asks: true;
                cancelled => {
                    root.asking = false;
                    root.cancels += 1;
                }
            }
            if root.adding: EscCloses {
                cancelled => { root.adding = false; }
                LineEdit {
                    init => { self.focus(); }
                }
            }
        }
    }
}

fn esc(probe: &Probe) {
    // Showing a conditional element happens on the next look at the tree.
    let _ = probe.window().size();
    let w = probe.window();
    let text: slint::SharedString = Key::Escape.into();
    w.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    w.dispatch_event(WindowEvent::KeyReleased { text });
}

#[test]
fn esc_answers_a_confirm_bar_and_closes_a_form() {
    i_slint_backend_testing::init_no_event_loop();
    let probe = Probe::new().expect("probe");
    probe.show().expect("show");

    probe.set_asking(true);
    esc(&probe);
    assert!(
        !probe.get_asking(),
        "the bar takes the keyboard and Esc cancels"
    );
    assert_eq!(probe.get_cancels(), 1);

    probe.set_adding(true);
    esc(&probe);
    assert!(
        !probe.get_adding(),
        "Esc in the form's box cancels the form"
    );

    // Nothing open: Esc does nothing.
    esc(&probe);
    assert_eq!(probe.get_cancels(), 1);
}
