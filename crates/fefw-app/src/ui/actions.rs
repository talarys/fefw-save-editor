//! Keyboard actions and their bindings.
use gpui_kit::{App, KeyBinding, actions};

actions!(fefw, [Save, Undo, Redo, Find, NextPage, Reload]);

pub fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-s", Save, None),
        KeyBinding::new("ctrl-z", Undo, None),
        KeyBinding::new("ctrl-y", Redo, None),
        KeyBinding::new("ctrl-f", Find, None),
        KeyBinding::new("ctrl-tab", NextPage, None),
        KeyBinding::new("f5", Reload, None),
    ]);
}
